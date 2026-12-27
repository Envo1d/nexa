//! Filters of the Library table columns that hold names: author, work and
//! tags. Several names of one column match any of them; columns combine.

use nexa_util::naming;
use rusqlite::types::Value;

use crate::catalog::Entry;

/// Stands for files without any value in the column.
pub const NO_VALUE: &str = "";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Artist,
    Copyright,
    Tag,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ColumnFilters {
    artists: Vec<String>,
    copyrights: Vec<String>,
    tags: Vec<String>,
}

impl ColumnFilters {
    pub fn selected(&self, column: Column) -> &[String] {
        match column {
            Column::Artist => &self.artists,
            Column::Copyright => &self.copyrights,
            Column::Tag => &self.tags,
        }
    }

    fn selected_mut(&mut self, column: Column) -> &mut Vec<String> {
        match column {
            Column::Artist => &mut self.artists,
            Column::Copyright => &mut self.copyrights,
            Column::Tag => &mut self.tags,
        }
    }

    pub fn toggle(&mut self, column: Column, name: &str) {
        let selected = self.selected_mut(column);
        match selected.iter().position(|item| item == name) {
            Some(position) => {
                selected.remove(position);
            }
            None => selected.push(name.to_owned()),
        }
    }

    pub fn clear(&mut self, column: Column) {
        self.selected_mut(column).clear();
    }

    /// Number of columns in use.
    pub fn active(&self) -> usize {
        usize::from(!self.artists.is_empty())
            + usize::from(!self.copyrights.is_empty())
            + usize::from(!self.tags.is_empty())
    }

    /// `AND` conditions over `media m`, binding the name keys into `values`.
    pub(crate) fn push_sql(&self, sql: &mut String, values: &mut Vec<Value>) {
        let columns = [
            (
                &self.artists,
                "m.artist_id IS NULL",
                "EXISTS(SELECT 1 FROM artists d WHERE d.id=m.artist_id AND d.name_key IN ({list}))",
            ),
            (
                &self.copyrights,
                "NOT EXISTS(SELECT 1 FROM media_copyrights l WHERE l.media_id=m.id)",
                concat!(
                    "EXISTS(SELECT 1 FROM media_copyrights l JOIN copyrights d ",
                    "ON d.id=l.copyright_id WHERE l.media_id=m.id AND d.name_key IN ({list}))",
                ),
            ),
            (
                &self.tags,
                "NOT EXISTS(SELECT 1 FROM media_tags l WHERE l.media_id=m.id)",
                concat!(
                    "EXISTS(SELECT 1 FROM media_tags l JOIN tags d ON d.id=l.tag_id ",
                    "WHERE l.media_id=m.id AND d.name_key IN ({list}))",
                ),
            ),
        ];

        for (selected, missing, named) in columns {
            if selected.is_empty() {
                continue;
            }

            let mut conditions = Vec::new();
            let mut placeholders = Vec::new();
            for name in selected {
                if name == NO_VALUE {
                    conditions.push(missing.to_owned());
                    continue;
                }

                values.push(Value::Text(naming::name_key(name)));
                placeholders.push(format!("?{}", values.len()));
            }
            if !placeholders.is_empty() {
                conditions.push(named.replace("{list}", &placeholders.join(",")));
            }

            sql.push_str(&format!(" AND ({})", conditions.join(" OR ")));
        }
    }

    /// The same filters for session-only records.
    pub(crate) fn matches(&self, entry: &Entry) -> bool {
        let artists: Vec<&String> = entry.details.artist.iter().collect();
        let copyrights: Vec<&String> = entry.details.copyrights.iter().collect();
        let tags: Vec<&String> = entry.tags.iter().collect();

        passes(&self.artists, &artists)
            && passes(&self.copyrights, &copyrights)
            && passes(&self.tags, &tags)
    }
}

fn passes(selected: &[String], names: &[&String]) -> bool {
    if selected.is_empty() {
        return true;
    }

    selected.iter().any(|wanted| {
        if wanted == NO_VALUE {
            return names.is_empty();
        }

        let wanted = naming::name_key(wanted);
        names.iter().any(|name| naming::name_key(name) == wanted)
    })
}
