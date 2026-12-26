//! What earlier passes of preparation found, so that an unchanged collection is
//! passed over without reading any of its files.

use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
    path::Path,
};

use sha2::{Digest, Sha256};

/// Changes when the layout changes; notes of another layout are dropped.
const HEADER: &str = "nexa-preparation-1";
/// Stands for the entry of a file whose thumbnail could not be made.
const FAILED: &str = "-";

#[derive(Debug, PartialEq, Eq)]
struct Record {
    revision: String,
    /// Cache entry name, or `None` after a failure.
    entry: Option<String>,
}

/// Records by a digest of the source path: no path is stored.
#[derive(Debug, Default)]
pub(super) struct Notes {
    records: HashMap<String, Record>,
    /// Cache limit for which a full cache has been announced.
    pub(super) announced_limit: Option<u64>,
}

/// What an earlier pass already settled about a source.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Settled {
    Prepared,
    Failed,
}

pub(super) fn key(path: &Path) -> String {
    Sha256::digest(path.as_os_str().as_encoded_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

impl Notes {
    /// Damaged lines are skipped; their files are simply checked again.
    pub(super) fn parse(text: &str, edge: u32) -> Self {
        let mut lines = text.lines();
        let mut notes = Self::default();
        let mut header = lines.next().unwrap_or_default().split('\t');

        if header.next() != Some(HEADER) || header.next() != Some(&edge.to_string()) {
            return notes;
        }

        notes.announced_limit = header.next().and_then(|limit| limit.parse().ok());

        for line in lines {
            let mut fields = line.split('\t');
            let (Some(key), Some(revision), Some(entry)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };

            notes.records.insert(
                key.to_owned(),
                Record {
                    revision: revision.to_owned(),
                    entry: (entry != FAILED).then(|| entry.to_owned()),
                },
            );
        }

        notes
    }

    pub(super) fn serialize(&self, edge: u32) -> String {
        let limit = self.announced_limit.map(|limit| limit.to_string());
        let mut text = format!("{HEADER}\t{edge}\t{}\n", limit.unwrap_or_default());

        for (key, record) in &self.records {
            let entry = record.entry.as_deref().unwrap_or(FAILED);
            let _ = writeln!(text, "{key}\t{}\t{entry}", record.revision);
        }

        text
    }

    /// `None` when the source changed, was never seen or its entry is gone.
    pub(super) fn settled(
        &self,
        key: &str,
        revision: &str,
        stored: &HashSet<String>,
    ) -> Option<Settled> {
        let record = self
            .records
            .get(key)
            .filter(|record| record.revision == revision)?;

        match &record.entry {
            None => Some(Settled::Failed),
            Some(entry) => stored.contains(entry).then_some(Settled::Prepared),
        }
    }

    pub(super) fn record(&mut self, key: String, revision: &str, entry: Option<String>) {
        self.records.insert(
            key,
            Record {
                revision: revision.to_owned(),
                entry,
            },
        );
    }

    /// Drops sources that are no longer listed. Returns whether any was.
    pub(super) fn retain(&mut self, keys: &HashSet<String>) -> bool {
        let before = self.records.len();
        self.records.retain(|key, _| keys.contains(key));

        self.records.len() != before
    }
}
