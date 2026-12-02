//! Explicit content-pair review decisions.

use rusqlite::params;

use nexa_catalog::catalog_db;
use nexa_platform::config::Paths;

pub(super) fn canonical_pair(left: String, right: String) -> Result<(String, String), String> {
    let valid = |value: &str| {
        value.len() == 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    };

    if !valid(&left) || !valid(&right) || left == right {
        return Err(
            nexa_util::i18n::text("Выберите два разных допустимых хеша содержимого").to_owned(),
        );
    }

    Ok(if left < right {
        (left, right)
    } else {
        (right, left)
    })
}

pub fn set_rejection(
    paths: &Paths,
    left: String,
    right: String,
    rejected: bool,
) -> Result<(), String> {
    let (left, right) = canonical_pair(left, right)?;
    let _guard = nexa_util::operations::lock()?;
    let connection = catalog_db::open_write(paths)?;

    if rejected {
        connection
            .execute(
                concat!(
                    "INSERT INTO duplicate_rejections(left_hash,right_hash,created_at) ",
                    "VALUES(?,?,?) ON CONFLICT(left_hash,right_hash) DO NOTHING",
                ),
                params![left, right, super::now()],
            )
            .map_err(|error| error.to_string())?;
    } else {
        connection
            .execute(
                "DELETE FROM duplicate_rejections WHERE left_hash=? AND right_hash=?",
                params![left, right],
            )
            .map_err(|error| error.to_string())?;
    }

    tracing::info!(
        operation = "duplicate_review",
        rejected,
        "Duplicate similarity review saved"
    );

    Ok(())
}
