use std::{
    collections::{BTreeSet, HashMap},
    path::PathBuf,
};

use rusqlite::params;

use crate::config::Paths;

#[derive(Default)]
pub(crate) struct Verification {
    pub(crate) checked: u64,
    pub(crate) missing: u64,
    pub(crate) unavailable: u64,
    pub(crate) roots: BTreeSet<String>,
}

pub(crate) fn verify(paths: &Paths) -> Result<Verification, String> {
    let mut connection = crate::catalog_db::open_write(paths)?;
    let mut cursor: Option<i64> = None;
    let mut report = Verification::default();

    loop {
        let rows = {
            let mut statement = connection
                .prepare(concat!(
                    "SELECT m.id,m.relative_path,m.file_revision,s.root_path FROM media m ",
                    "JOIN sources s ON s.id=m.source_id WHERE (?1 IS NULL OR m.id>?1) ",
                    "ORDER BY m.id LIMIT 128",
                ))
                .map_err(|error| error.to_string())?;
            let rows = statement
                .query_map([cursor], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                })
                .map_err(|error| error.to_string())?;
            let mut values = Vec::new();

            for row in rows {
                values.push(row.map_err(|error| error.to_string())?);
            }

            values
        };

        if rows.is_empty() {
            break;
        }

        cursor = rows.last().map(|row| row.0);
        let mut readable_roots = HashMap::new();
        let probes = rows
            .into_iter()
            .map(|(id, relative, stored, root)| {
                let root = PathBuf::from(root);
                let readable = *readable_roots
                    .entry(root.clone())
                    .or_insert_with(|| root.is_dir() && std::fs::read_dir(&root).is_ok());
                let state = if !readable {
                    None
                } else {
                    match std::fs::symlink_metadata(root.join(&relative)) {
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                            Some((false, false))
                        }
                        Ok(metadata)
                            if metadata.is_file() && !metadata.file_type().is_symlink() =>
                        {
                            let extension = root
                                .join(&relative)
                                .extension()
                                .and_then(|value| value.to_str())
                                .unwrap_or("")
                                .to_ascii_lowercase();

                            if crate::indexing::kind_for_extension(&extension).is_none() {
                                None
                            } else {
                                crate::disk_sync::revision(&root.join(&relative))
                                    .ok()
                                    .map(|revision| (true, Some(revision) != stored))
                            }
                        }
                        _ => None,
                    }
                };
                let unavailable_root = (!readable).then(|| root.to_string_lossy().into_owned());

                (id, state, unavailable_root)
            })
            .collect::<Vec<_>>();
        let transaction = connection
            .transaction()
            .map_err(|error| error.to_string())?;

        for (id, state, root) in probes {
            if let Some(root) = root {
                report.roots.insert(root);
            }

            report.checked += 1;
            let Some((present, changed)) = state else {
                report.unavailable += 1;

                continue;
            };

            if !present {
                report.missing += 1;
            }

            transaction
                .execute(
                    concat!(
                        "UPDATE media SET availability=CASE WHEN ?1 THEN availability ELSE 'missing' END,",
                        "metadata_state=CASE WHEN ?2 THEN 'pending' ELSE metadata_state END,",
                        "updated_at=?3 WHERE id=?4 ",
                        "AND NOT EXISTS(SELECT 1 FROM file_operations o WHERE o.media_id=media.id) ",
                        "AND NOT EXISTS(SELECT 1 FROM media_replacements r WHERE r.finished=0 ",
                        "AND (r.main_id=media.id OR r.stage_id=media.id))",
                    ),
                    params![present, changed, super::now_ms(), id],
                )
                .map_err(|error| error.to_string())?;
        }

        transaction.commit().map_err(|error| error.to_string())?;
    }

    if report.unavailable != 0 {
        tracing::warn!(
            unavailable = report.unavailable,
            "Health check preserved unverified files and unavailable roots"
        );
    }

    Ok(report)
}
