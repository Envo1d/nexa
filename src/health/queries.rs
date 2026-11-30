use rusqlite::params;

use crate::config::Paths;

const CATEGORIES: [&str; 4] = ["missing", "operations", "previews", "metadata"];

/// Reference issue query. Numbered parameters keep the CTE readable.
const ISSUES: &str = concat!(
    "WITH issues(category,key,media_id,path,kind,reason,technical,collection) AS (",
    "SELECT 'missing','missing-'||m.id,m.id,s.root_path||'/'||m.relative_path,",
    "m.kind,'missing',0,CASE WHEN m.needs_distribution=0 AND (m.library_assignment IS NOT NULL OR ",
    "s.kind='library') THEN 'library' ELSE 'stage' END ",
    "FROM media m JOIN sources s ON s.id=m.source_id WHERE m.availability='missing' UNION ALL ",
    "SELECT 'operations','move-'||o.media_id,o.media_id,",
    "o.source_root||'/'||o.source_relative,'','move',0,'' FROM file_operations o UNION ALL ",
    "SELECT 'operations','replacement-'||r.id,r.main_id,",
    "r.old_root||'/'||r.old_relative,'','replacement',0,'' FROM media_replacements r ",
    "WHERE r.finished=0 UNION ALL ",
    "SELECT 'operations','sync',NULL,'','',?1,0,'' WHERE ?1 IS NOT NULL UNION ALL ",
    "SELECT 'previews','preview-'||m.id,m.id,s.root_path||'/'||m.relative_path,",
    "m.kind,json_extract(p.value,'$.reason'),0,'' FROM json_each(?2) p ",
    "JOIN media m ON m.id=json_extract(p.value,'$.id') JOIN sources s ON s.id=m.source_id ",
    "WHERE m.availability='present' AND s.root_path||'/'||m.relative_path=json_extract(p.value,'$.path') UNION ALL ",
    "SELECT 'operations','source-'||p.value,NULL,p.value,'','source',0,'' ",
    "FROM json_each(?3) p UNION ALL ",
    "SELECT 'metadata','metadata-'||m.id,m.id,s.root_path||'/'||m.relative_path,",
    "m.kind,CASE WHEN m.metadata_state<>'ready' OR m.width IS NULL OR m.height IS NULL ",
    "THEN 'technical' ELSE 'annotations' END,",
    "m.metadata_state<>'ready' OR m.width IS NULL OR m.height IS NULL,",
    "CASE WHEN m.needs_distribution=0 AND (m.library_assignment IS NOT NULL OR ",
    "s.kind='library') THEN 'library' ELSE 'stage' END ",
    "FROM media m JOIN sources s ON s.id=m.source_id LEFT JOIN video_metadata v ON v.media_id=m.id ",
    "WHERE m.availability='present' AND (m.metadata_state<>'ready' OR m.width IS NULL ",
    "OR m.height IS NULL OR (((s.kind='library' AND s.is_active=1) OR m.library_assignment ",
    "IS NOT NULL) AND m.needs_distribution=0 AND (m.artist_id IS NULL OR NOT EXISTS ",
    "(SELECT 1 FROM media_copyrights c WHERE c.media_id=m.id) OR (m.kind='video' AND ",
    "(v.title IS NULL OR trim(v.title)='')))))) ",
);

pub(crate) struct Issue {
    pub(crate) key: String,
    pub(crate) media_id: Option<i64>,
    pub(crate) path: String,
    pub(crate) kind: String,
    pub(crate) reason: String,
    pub(crate) technical: bool,
    pub(crate) collection: String,
}

#[derive(Default)]
pub(crate) struct HealthPage {
    pub(crate) counts: [usize; 4],
    pub(crate) total: usize,
    pub(crate) issues: Vec<Issue>,
}

pub(super) fn browse(
    paths: &Paths,
    category: &str,
    offset: usize,
    previews: &str,
    roots: &[String],
    sync_error: Option<&str>,
) -> Result<HealthPage, String> {
    let index = CATEGORIES
        .iter()
        .position(|value| *value == category)
        .ok_or_else(|| crate::i18n::text("Недопустимая категория состояния").to_owned())?;
    let connection = crate::catalog_db::open_read(paths)?;
    let roots = serde_json::to_string(roots).map_err(|error| error.to_string())?;
    let mut counts = [0_usize; 4];
    let mut statement = connection
        .prepare(&format!(
            "{ISSUES}SELECT category,count(*) count FROM issues GROUP BY category"
        ))
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map(params![sync_error, previews, roots], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(|error| error.to_string())?;

    for row in rows {
        let (category, count) = row.map_err(|error| error.to_string())?;

        if let Some(index) = CATEGORIES.iter().position(|value| *value == category) {
            counts[index] = usize::try_from(count).unwrap_or(0);
        }
    }

    drop(statement);
    let mut statement = connection
        .prepare(&format!(
            "{}SELECT key,media_id,path,kind,reason,technical,collection \
             FROM issues WHERE category=?4 ORDER BY key LIMIT 100 OFFSET ?5",
            ISSUES
        ))
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map(
            params![
                sync_error,
                previews,
                roots,
                category,
                i64::try_from(offset).unwrap_or(i64::MAX)
            ],
            |row| {
                Ok(Issue {
                    key: row.get(0)?,
                    media_id: row.get(1)?,
                    path: row.get(2)?,
                    kind: row.get(3)?,
                    reason: row.get(4)?,
                    technical: row.get::<_, i64>(5)? != 0,
                    collection: row.get(6)?,
                })
            },
        )
        .map_err(|error| error.to_string())?;
    let mut issues = Vec::new();

    for row in rows {
        issues.push(row.map_err(|error| error.to_string())?);
    }

    Ok(HealthPage {
        counts,
        total: counts[index],
        issues,
    })
}
