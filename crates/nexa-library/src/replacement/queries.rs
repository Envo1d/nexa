//! Replacement source and target queries; no filesystem mutation.

use rusqlite::{params_from_iter, types::Value};

use super::{
    Candidates, Record, SELECT_BODY, SELECT_FROM, Source, candidate, is_main, is_stage, root,
    search_values, stage_prefix,
};
use nexa_catalog::catalog_db;
use nexa_platform::config::{Config, Paths};

pub fn source(
    paths: &Paths,
    settings: &Config,
    stage_id: i64,
    preferred_main_id: Option<i64>,
) -> Result<Source, String> {
    let connection = catalog_db::open_read(paths)?;

    root(settings)?;

    let row = super::record(&connection, stage_id)?;

    if !is_stage(&row, settings) {
        return Err(nexa_util::i18n::text("Выберите доступный файл из входящих").to_owned());
    }

    let has_annotations: bool = connection
        .query_row(
            concat!(
                "SELECT artist_id IS NOT NULL OR favorite=1 OR EXISTS(SELECT 1 FROM media_tags ",
                "WHERE media_id=m.id) OR EXISTS(SELECT 1 FROM media_copyrights WHERE ",
                "media_id=m.id) OR EXISTS(SELECT 1 FROM media_characters WHERE media_id=m.id) OR ",
                "EXISTS(SELECT 1 FROM video_metadata WHERE media_id=m.id AND title IS NOT NULL) ",
                "FROM media m WHERE id=?",
            ),
            [stage_id],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;

    let preferred = match preferred_main_id {
        Some(preferred_id) => {
            let target = super::record(&connection, preferred_id)?;

            if !is_main(&target, settings) || target.kind != row.kind {
                return Err(
                    nexa_util::i18n::text("Файл находится вне текущей библиотеки").to_owned(),
                );
            }

            Some(
                candidate(&connection, vec![target], false)?
                    .into_iter()
                    .next()
                    .ok_or_else(|| nexa_util::i18n::text("Медиафайл недоступен").to_owned())?,
            )
        }
        None => None,
    };

    let file = candidate(&connection, vec![row], true)?
        .into_iter()
        .next()
        .ok_or_else(|| nexa_util::i18n::text("Медиафайл недоступен").to_owned())?;

    Ok(Source {
        preferred,
        file,
        sync_with_disk: settings.sync_structure,
        has_annotations,
    })
}

/// The independent picker searches the full Main database, not the current page.
pub fn candidates(
    paths: &Paths,
    settings: &Config,
    kind: &str,
    search: &str,
    after: Option<&str>,
) -> Result<Candidates, String> {
    let after = after.map(parse_cursor).transpose()?.unwrap_or(0);

    if !matches!(kind, "image" | "video") || after == i64::MIN || search.len() > 512 {
        return Err(nexa_util::i18n::text("Некорректный поиск файла для замены").to_owned());
    }

    let library = root(settings)?;
    let connection = catalog_db::open_read(paths)?;
    let stage_prefix = settings.staging_path.as_deref().and_then(stage_prefix);
    let mut values = vec![
        Value::Text(kind.to_owned()),
        Value::Text(library.clone()),
        Value::Text(library.clone()),
    ];
    let mut sql = format!(
        concat!(
            "{SELECT_BODY}{SELECT_FROM} WHERE m.id>0 AND m.kind=?1 AND ",
            "m.availability='present' AND m.needs_distribution=0 AND ",
            "(m.library_assignment=?2 OR (s.kind='library' AND s.path_key=?3))",
        ),
        SELECT_BODY = SELECT_BODY,
        SELECT_FROM = SELECT_FROM,
    );

    if let Some(prefix) = &stage_prefix {
        values.push(Value::Integer(prefix.chars().count() as i64));
        values.push(Value::Text(prefix.clone()));
        sql.push_str(
            " AND (m.library_assignment=?2 OR substr(replace(s.root_path || '/' || \
             m.relative_path,char(92),'/'),1,?4) COLLATE NOCASE != ?5)",
        );
    }

    for key in search_values(search) {
        values.push(key);
        let index = values.len();
        sql.push_str(&format!(
            concat!(
                " AND (EXISTS(SELECT 1 FROM artists d WHERE d.id=m.artist_id ",
                "AND d.name_key=?{index}) OR EXISTS(SELECT 1 FROM media_copyrights l ",
                "JOIN copyrights d ON d.id=l.copyright_id WHERE l.media_id=m.id ",
                "AND d.name_key=?{index}) OR EXISTS(SELECT 1 FROM media_characters l ",
                "JOIN characters d ON d.id=l.character_id WHERE l.media_id=m.id ",
                "AND d.name_key=?{index}) OR EXISTS(SELECT 1 FROM media_tags l ",
                "JOIN tags d ON d.id=l.tag_id WHERE l.media_id=m.id AND d.name_key=?{index}))",
            ),
            index = index,
        ));
    }

    values.push(Value::Integer(after));
    let cursor_index = values.len();
    sql.push_str(&format!(
        " AND m.id>?{cursor_index} ORDER BY m.id LIMIT 51",
        cursor_index = cursor_index,
    ));

    tracing::debug!(
        kind,
        after,
        search_match = "metadata_exact",
        "Loading replacement candidates using Main metadata filters"
    );

    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map(params_from_iter(values.iter()), Record::read)
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    let more = rows.len() > 50;
    let mut rows = rows;
    rows.truncate(50);
    let next = if more {
        rows.last().map(|row| row.id.to_string())
    } else {
        None
    };
    let files = candidate(&connection, rows, false)?;

    Ok(Candidates { files, next })
}

fn parse_cursor(value: &str) -> Result<i64, String> {
    value
        .parse::<i64>()
        .ok()
        .filter(|id| *id != 0 && *id != i64::MIN)
        .ok_or_else(|| nexa_util::i18n::text("Некорректный поиск файла для замены").to_owned())
}

#[cfg(test)]
mod tests {
    use super::parse_cursor;

    #[test]
    fn cursor_rejects_zero_and_invalid_values() {
        assert_eq!(parse_cursor("7").unwrap(), 7);

        for value in ["0", "-9223372036854775808", "bad"] {
            assert!(parse_cursor(value).is_err(), "{value}");
        }
    }
}
