//! Disk-sync target planning: group eligible Library records and derive names.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{Naming, component, current_position, distribution_order_key};
use nexa_platform::config::Config;
use nexa_util::naming::name_key;

pub(super) struct Target {
    pub(super) id: i64,
    pub(super) folder: PathBuf,
    pub(super) stem: String,
    pub(super) extension: String,
    pub(super) current_root: String,
    pub(super) current_relative: String,
    pub(super) position: Option<i64>,
    pub(super) kind: String,
    /// Artist, copyright and name base, for listing the group.
    pub(super) label: String,
    incoming_position: Option<i64>,
}

struct RowData {
    id: i64,
    kind: String,
    extension: String,
    original_filename: String,
    relative_path: String,
    naming_order_key: Option<String>,
    naming_order: Option<i64>,
    root_path: String,
    artist: String,
    title: Option<String>,
}

impl RowData {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            kind: row.get(1)?,
            extension: row.get(2)?,
            original_filename: row.get(3)?,
            relative_path: row.get(4)?,
            naming_order_key: row.get(6)?,
            naming_order: row.get(7)?,
            root_path: row.get(8)?,
            artist: row.get(9)?,
            title: row.get(10)?,
        })
    }
}

/// The folder, file stem and extension of a managed file, or `None` for a
/// video that has no title yet.
pub(super) fn derive(
    settings: &Config,
    naming: &Naming<'_>,
) -> Result<Option<(PathBuf, String, String)>, String> {
    let characters = naming.characters;
    let base = if naming.video {
        let Some(title) = naming.title.filter(|title| !title.trim().is_empty()) else {
            return Ok(None);
        };

        if characters.is_empty() {
            title.to_owned()
        } else {
            format!(
                "{} - {title}",
                characters.join(&settings.character_separator)
            )
        }
    } else if characters.is_empty() {
        naming.fallback.to_owned()
    } else {
        characters.join(&settings.character_separator)
    };
    let stem = component(&format!("{base} [{}]", naming.artist))?;
    let extension = component(naming.extension)?.to_lowercase();
    let mut folder = PathBuf::new();

    if settings.copyright_directory
        && let Some(copyright) = naming.copyright
    {
        folder.push(component(copyright)?);
    }

    if settings.artist_directory {
        folder.push(component(naming.artist)?);
    }

    if naming.video && !settings.video_subfolder.trim().is_empty() {
        folder.push(component(&settings.video_subfolder)?);
    } else if extension == "gif" && !settings.gif_subfolder.trim().is_empty() {
        folder.push(component(&settings.gif_subfolder)?);
    }

    Ok(Some((folder, stem, extension)))
}

pub(super) fn grouped_targets(
    connection: &Connection,
    root: &str,
    settings: &Config,
) -> Result<BTreeMap<String, Vec<Target>>, String> {
    let mut groups: BTreeMap<String, Vec<Target>> = BTreeMap::new();
    let incoming_key = distribution_order_key(root)?;
    let mut cursor = 0;

    loop {
        let rows = {
            let mut statement = connection
                .prepare(concat!(
                    "SELECT m.id,m.kind,m.extension,m.original_filename,m.relative_path,",
                    "m.file_revision,m.naming_order_key,m.naming_order,s.root_path,a.name artist,",
                    "v.title FROM media m JOIN sources s ON s.id=m.source_id JOIN artists a ON ",
                    "a.id=m.artist_id LEFT JOIN video_metadata v ON v.media_id=m.id WHERE m.id>? ",
                    "AND m.availability='present' AND m.needs_distribution=0 AND ",
                    "(m.library_assignment=? OR (s.kind='library' AND s.path_key=?)) ",
                    "ORDER BY m.id LIMIT 128",
                ))
                .map_err(|error| error.to_string())?;
            statement
                .query_map(params![cursor, root, root], RowData::from_row)
                .map_err(|error| error.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| error.to_string())?
        };

        if rows.is_empty() {
            break;
        }

        for row in rows {
            cursor = row.id;

            let mut characters_statement = connection
                .prepare(concat!(
                    "SELECT c.name FROM media_characters l JOIN characters c ON c.id=l.character_id ",
                    "WHERE l.media_id=? ORDER BY c.name_key,c.id",
                ))
                .map_err(|error| error.to_string())?;
            let characters = characters_statement
                .query_map([row.id], |row| row.get::<_, String>(0))
                .map_err(|error| error.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| error.to_string())?;
            let copyright: Option<String> = connection
                .query_row(
                    concat!(
                        "SELECT c.name FROM media_copyrights l JOIN copyrights c ON c.id=l.copyright_id ",
                        "WHERE l.media_id=? ORDER BY c.name_key,c.id LIMIT 1",
                    ),
                    [row.id],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|error| error.to_string())?;

            let fallback = Path::new(&row.original_filename)
                .file_stem()
                .and_then(|value| value.to_str())
                .ok_or("Invalid original filename")?;
            let naming = Naming {
                video: row.kind == "video",
                characters: &characters,
                copyright: copyright.as_deref(),
                artist: &row.artist,
                title: row.title.as_deref(),
                fallback,
                extension: &row.extension,
            };
            let Some((folder, stem, extension)) = derive(settings, &naming)? else {
                continue;
            };

            let key = name_key(&folder.join(&stem).to_string_lossy());
            let key =
                serde_json::to_string(&(root, key, "stem")).map_err(|error| error.to_string())?;
            let legacy_key =
                name_key(&folder.join(format!("{stem}.{extension}")).to_string_lossy());
            let legacy_key =
                serde_json::to_string(&(root, legacy_key)).map_err(|error| error.to_string())?;
            let saved_position = row.naming_order_key.as_deref() == Some(key.as_str())
                || row.naming_order_key.as_deref() == Some(legacy_key.as_str());
            let position = if saved_position {
                row.naming_order
            } else {
                None
            };
            let incoming_position =
                if row.naming_order_key.as_deref() == Some(incoming_key.as_str()) {
                    row.naming_order
                } else {
                    None
                };
            let name_base = if !characters.is_empty() {
                characters.join(", ")
            } else if naming.video {
                naming.title.unwrap_or(fallback).to_owned()
            } else {
                fallback.to_owned()
            };
            let parts = [
                Some(row.artist.as_str()),
                copyright.as_deref(),
                Some(name_base.as_str()),
            ];
            let label = parts.into_iter().flatten().collect::<Vec<_>>().join(" · ");
            let target = Target {
                id: row.id,
                folder,
                stem,
                extension,
                current_root: row.root_path,
                current_relative: row.relative_path,
                position,
                kind: row.kind,
                label,
                incoming_position,
            };

            groups.entry(key).or_default().push(target);
        }
    }

    for group in groups.values_mut() {
        group.sort_by_cached_key(|target| {
            if let Some(position) = target.position {
                (0, position, 0, target.id)
            } else if let Some(position) = current_position(target, root) {
                (1, 0, position, target.id)
            } else {
                (
                    2,
                    target.incoming_position.unwrap_or(i64::MAX),
                    0,
                    target.id,
                )
            }
        });
    }

    Ok(groups)
}

pub(super) fn targets(
    connection: &Connection,
    root: &str,
    settings: &Config,
) -> Result<Vec<(i64, String, String, String)>, String> {
    let groups = grouped_targets(connection, root, settings)?;
    let mut result = Vec::new();

    for group in groups.into_values() {
        let count = group.len();

        for (index, target) in group.into_iter().enumerate() {
            let suffix = if count > 1 {
                format!(" - {}", index + 1)
            } else {
                String::new()
            };
            let filename = component(&format!("{}{suffix}.{}", target.stem, target.extension))?;

            result.push((
                target.id,
                target.folder.join(filename).to_string_lossy().into_owned(),
                target.current_root,
                target.current_relative,
            ));
        }
    }

    Ok(result)
}
