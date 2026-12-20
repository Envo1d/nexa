//! Catalog-backed deletion, mirroring the reference `stage_file_action`
//! `delete` command: each file is checked against the current Library or Stage
//! selection and its stored revision, moved to the Windows Recycle Bin, then
//! removed from the catalog.

use std::path::{Component, Path, PathBuf};

use rusqlite::{OptionalExtension, params};

use nexa_catalog::catalog_db;
use nexa_platform::config::{Config, Paths};

#[derive(Debug, Default)]
pub struct Report {
    pub succeeded: Vec<i64>,
    pub failed: Vec<String>,
}

struct ActionFile {
    root_path: String,
    kind: String,
    relative_path: String,
    file_revision: Option<String>,
    needs_distribution: bool,
    library_assignment: Option<String>,
}

/// Deletes 1-500 catalog files. Failures are reported per file.
pub fn delete(
    paths: &Paths,
    config: &Config,
    library: bool,
    ids: &[i64],
) -> Result<Report, String> {
    if ids.is_empty() || ids.len() > 500 {
        return Err("Choose 1-500 files".into());
    }
    crate::disk_sync::recover_catalog(paths)?;

    let root = if library {
        config.library_path.as_deref()
    } else {
        config.staging_path.as_deref()
    }
    .map(|value| Path::new(value).components().collect::<PathBuf>());
    let connection = catalog_db::open_write(paths)?;
    let mut report = Report::default();

    tracing::info!(library, count = ids.len(), "Media file action started");
    for &id in ids {
        match delete_one(&connection, root.as_deref(), library, id) {
            Ok(()) => report.succeeded.push(id),
            Err(error) => {
                tracing::warn!(media_id = id, reason = %error, "Media file action failed");
                report.failed.push(format!("File {id}: {error}"));
            }
        }
    }
    tracing::info!(
        succeeded = report.succeeded.len(),
        failed = report.failed.len(),
        "Media file action completed"
    );

    Ok(report)
}

fn delete_one(
    connection: &rusqlite::Connection,
    configured_root: Option<&Path>,
    library: bool,
    id: i64,
) -> Result<(), String> {
    let file = connection
        .query_row(
            concat!(
                "SELECT s.root_path,s.kind,m.relative_path,m.file_revision,m.needs_distribution,",
                "m.library_assignment FROM media m JOIN sources s ON s.id=m.source_id ",
                "WHERE m.id=? AND m.availability='present'",
            ),
            [id],
            |row| {
                Ok(ActionFile {
                    root_path: row.get(0)?,
                    kind: row.get(1)?,
                    relative_path: row.get(2)?,
                    file_revision: row.get(3)?,
                    needs_distribution: row.get::<_, i64>(4)? != 0,
                    library_assignment: row.get(5)?,
                })
            },
        )
        .optional()
        .map_err(|_| "Cannot read file record")?
        .ok_or("File record is unavailable")?;

    let matches_root = configured_root == Some(Path::new(&file.root_path));
    let eligible = if library {
        let assigned = configured_root.is_some()
            && file.library_assignment.as_deref() == configured_root.and_then(Path::to_str);
        (assigned || file.kind == "library" && matches_root) && !file.needs_distribution
    } else {
        file.needs_distribution
            || file.kind == "stage" && matches_root && file.library_assignment.is_none()
    };
    if !eligible {
        return Err("File is outside the current media selection".into());
    }

    let root = PathBuf::from(&file.root_path);
    let path = checked_action_path(&root, &file.relative_path)?;
    if let Some(expected) = file.file_revision
        && crate::disk_sync::revision(&path)? != expected
    {
        return Err("File changed; rescan its source before deleting".into());
    }
    recycle_file(&path)?;

    connection
        .execute("DELETE FROM media WHERE id=?", params![id])
        .map_err(|_| "File deleted, but database cleanup failed; rescan its source")?;

    Ok(())
}

fn checked_action_path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    if !root.is_absolute() {
        return Err("Source folder must be absolute".into());
    }
    let relative = Path::new(relative);
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err("Invalid stored file path".into());
    }

    let path = root.join(relative);
    let metadata = std::fs::symlink_metadata(&path).map_err(|_| "File is unavailable on disk")?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err("Only regular files are supported".into());
    }
    let canonical_root = root
        .canonicalize()
        .map_err(|_| "Source folder is unavailable")?;
    let canonical = path
        .canonicalize()
        .map_err(|_| "File is unavailable on disk")?;
    if !canonical.starts_with(canonical_root) {
        return Err("File resolves outside its source folder".into());
    }

    Ok(path)
}

#[cfg(windows)]
pub(crate) fn recycle_file(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        Win32::UI::Shell::{
            FO_DELETE, FOF_ALLOWUNDO, FOF_NO_CONNECTED_ELEMENTS, FOF_NOCONFIRMATION,
            FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW,
        },
        core::PCWSTR,
    };

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
    if wide[..wide.len() - 2].contains(&0) {
        return Err("Invalid file path".into());
    }

    let mut operation = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(wide.as_ptr()),
        fFlags: (FOF_ALLOWUNDO.0
            | FOF_NOCONFIRMATION.0
            | FOF_WANTNUKEWARNING.0
            | FOF_NO_CONNECTED_ELEMENTS.0) as u16,
        ..Default::default()
    };
    // SAFETY: the fully qualified, double-NUL path outlives this synchronous Shell call.
    let result = unsafe { SHFileOperationW(&mut operation) };
    if result != 0 || operation.fAnyOperationsAborted.as_bool() {
        return Err("Windows could not delete the file, or deletion was cancelled".into());
    }
    if path.try_exists().map_err(|_| "Cannot verify deletion")? {
        return Err("File still exists after deletion".into());
    }

    Ok(())
}

#[cfg(not(windows))]
pub(crate) fn recycle_file(_path: &Path) -> Result<(), String> {
    Err("File recycling is currently supported on Windows only".into())
}
