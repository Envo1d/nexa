//! Versioned fingerprint reuse and short catalog persistence.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

use super::fingerprints;

pub(super) const VERSION: i64 = 1;

#[derive(Clone)]
pub(super) struct Fingerprint {
    pub(super) media_id: i64,
    pub(super) revision: String,
    pub(super) kind: String,
    pub(super) algorithm_version: i64,
    pub(super) sha256: String,
    pub(super) visual: Option<String>,
    pub(super) visual_retry: bool,
}

pub(super) fn get(connection: &Connection, id: i64) -> Result<Option<Fingerprint>, String> {
    connection
        .query_row(
            concat!(
                "SELECT media_id,revision,kind,algorithm_version,sha256,visual,visual_retry ",
                "FROM duplicate_fingerprints WHERE media_id=?",
            ),
            [id],
            |row| {
                Ok(Fingerprint {
                    media_id: row.get(0)?,
                    revision: row.get(1)?,
                    kind: row.get(2)?,
                    algorithm_version: row.get(3)?,
                    sha256: row.get(4)?,
                    visual: row.get(5)?,
                    visual_retry: row.get(6)?,
                })
            },
        )
        .optional()
        .map_err(|error| error.to_string())
}

pub(super) fn resolve(
    id: i64,
    root: &Path,
    relative: &str,
    expected: Option<&str>,
    kind: &str,
    cached: Option<Fingerprint>,
) -> Result<(Fingerprint, bool), String> {
    let current = fingerprints::current_revision(root, relative, expected)?;

    if let Some(mut cached) = cached {
        let reusable = cached.algorithm_version == VERSION
            && cached.kind == kind
            && cached.revision == current;

        if reusable {
            if cached.visual_retry && kind == "image" {
                let path = root
                    .join(relative)
                    .canonicalize()
                    .map_err(|_| "Cannot inspect file")?;

                (cached.visual, cached.visual_retry) = fingerprints::visual(&path);
            }

            if fingerprints::current_revision(root, relative, expected)? != current {
                return Err("File changed during cached fingerprint validation".into());
            }

            return Ok((cached, true));
        }
    }

    let (sha256, visual, revision, visual_retry) =
        fingerprints::read(root, relative, expected, kind == "image")?;

    Ok((
        Fingerprint {
            media_id: id,
            revision,
            kind: kind.into(),
            algorithm_version: VERSION,
            sha256,
            visual,
            visual_retry,
        },
        false,
    ))
}

pub(super) fn persist(
    connection: &mut Connection,
    fingerprints: &[Fingerprint],
    invalid: &[i64],
) -> Result<(), String> {
    let transaction = connection
        .transaction()
        .map_err(|error| error.to_string())?;

    for id in invalid {
        transaction
            .execute("DELETE FROM duplicate_fingerprints WHERE media_id=?", [id])
            .map_err(|error| error.to_string())?;
    }

    for fingerprint in fingerprints {
        transaction
            .execute(
                concat!(
                    "INSERT INTO duplicate_fingerprints(media_id,revision,kind,algorithm_version,",
                    "sha256,visual,visual_retry,updated_at) VALUES(?,?,?,?,?,?,?,?) ",
                    "ON CONFLICT(media_id) DO UPDATE SET revision=excluded.revision,",
                    "kind=excluded.kind,algorithm_version=excluded.algorithm_version,",
                    "sha256=excluded.sha256,visual=excluded.visual,",
                    "visual_retry=excluded.visual_retry,updated_at=excluded.updated_at",
                ),
                params![
                    fingerprint.media_id,
                    fingerprint.revision,
                    fingerprint.kind,
                    fingerprint.algorithm_version,
                    fingerprint.sha256,
                    fingerprint.visual,
                    fingerprint.visual_retry,
                    super::now(),
                ],
            )
            .map_err(|error| error.to_string())?;
    }

    transaction.commit().map_err(|error| error.to_string())
}
