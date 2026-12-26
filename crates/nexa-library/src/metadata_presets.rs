//! Durable reusable metadata presets.
//!
//! Presets only snapshot artist, copyrights, qualified characters and tags; they
//! never change media, taxonomy or the distribution draft. The stored JSON shape
//! (`metadata_presets.metadata`) must stay compatible with existing catalogs.

use std::collections::HashSet;

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use nexa_catalog::catalog_db;
use nexa_platform::config::Paths;
use nexa_util::naming::name_key;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Character {
    pub name: String,
    pub copyright: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Metadata {
    pub artist: String,
    pub copyrights: Vec<String>,
    pub characters: Vec<Character>,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub id: i64,
    pub name: String,
    pub metadata: Metadata,
}

pub fn list(paths: &Paths) -> Result<Vec<Preset>, String> {
    let connection = catalog_db::open_write(paths)?;
    let mut statement = connection
        .prepare(concat!(
            "SELECT id, name, metadata FROM metadata_presets ",
            "ORDER BY name_key, id",
        ))
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(|error| error.to_string())?;
    let mut presets = Vec::new();

    for row in rows {
        let (id, name, metadata) = row.map_err(|error| error.to_string())?;
        let metadata = serde_json::from_str(&metadata).map_err(|error| error.to_string())?;
        presets.push(Preset { id, name, metadata });
    }

    Ok(presets)
}

pub fn save(
    paths: &Paths,
    id: Option<i64>,
    name: &str,
    metadata: Metadata,
) -> Result<Preset, String> {
    let name = clean(name)?;
    let metadata = validate(metadata)?;
    let json = serde_json::to_string(&metadata).map_err(|error| error.to_string())?;
    let key = name_key(&name);
    let connection = catalog_db::open_write(paths)?;

    let stored_id = if let Some(id) = id {
        connection
            .query_row(
                concat!(
                    "UPDATE metadata_presets SET name=?, name_key=?, metadata=? ",
                    "WHERE id=? RETURNING id",
                ),
                params![name, key, json, id],
                |row| row.get::<_, i64>(0),
            )
            .optional()
            .map_err(unique_error)?
            .ok_or("This preset no longer exists. Reload the presets.")?
    } else {
        connection
            .query_row(
                concat!(
                    "INSERT INTO metadata_presets(name, name_key, metadata) ",
                    "VALUES (?, ?, ?) RETURNING id",
                ),
                params![name, key, json],
                |row| row.get::<_, i64>(0),
            )
            .map_err(unique_error)?
    };

    tracing::info!(
        operation = "metadata_presets",
        updated = id.is_some(),
        "Metadata preset saved"
    );

    Ok(Preset {
        id: stored_id,
        name,
        metadata,
    })
}

pub fn delete(paths: &Paths, id: i64) -> Result<(), String> {
    let connection = catalog_db::open_write(paths)?;
    let deleted = connection
        .execute("DELETE FROM metadata_presets WHERE id=?", [id])
        .map_err(|error| error.to_string())?;

    if deleted == 0 {
        return Err("This preset no longer exists. Reload the presets.".into());
    }

    tracing::info!(operation = "metadata_presets", "Metadata preset deleted");

    Ok(())
}

fn unique_error(error: rusqlite::Error) -> String {
    if error.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) {
        "A preset with this name already exists.".into()
    } else {
        error.to_string()
    }
}

fn clean(value: &str) -> Result<String, String> {
    let value: String = value.trim().nfc().collect();

    if value.is_empty() || value.chars().count() > 256 || value.chars().any(char::is_control) {
        return Err(
            "Use a nonempty name of at most 256 characters without control characters.".into(),
        );
    }

    Ok(value)
}

fn clean_names(values: Vec<String>) -> Result<Vec<String>, String> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();

    for value in values {
        let value = clean(&value)?;

        if seen.insert(name_key(&value)) {
            result.push(value);
        }
    }

    Ok(result)
}

fn validate(mut metadata: Metadata) -> Result<Metadata, String> {
    if metadata.copyrights.len() > 500
        || metadata.characters.len() > 500
        || metadata.tags.len() > 500
    {
        return Err("A preset supports at most 500 entries per field.".into());
    }

    metadata.artist = clean(&metadata.artist)?;
    metadata.copyrights = clean_names(metadata.copyrights)?;
    metadata.tags = clean_names(metadata.tags)?;

    let mut seen = HashSet::new();
    let mut characters = Vec::new();

    for character in metadata.characters {
        let name = clean(&character.name)?;
        let copyright = clean(&character.copyright)?;
        let key = name_key(&copyright);
        let copyright = metadata
            .copyrights
            .iter()
            .find(|value| name_key(value) == key)
            .ok_or("Every character must belong to a selected copyright.")?
            .clone();

        if seen.insert((key, name_key(&name))) {
            characters.push(Character { name, copyright });
        }
    }

    metadata.characters = characters;

    Ok(metadata)
}

#[cfg(test)]
mod tests;
