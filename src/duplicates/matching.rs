//! Reference duplicate matcher.
//!
//! Exact groups use one content-hash anchor. Similar images use a metric tree and
//! are never grouped transitively. Content-pair rejections suppress only visual
//! matches and survive renaming because they key hashes, not record IDs.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::File;

const MAX_DISTANCE: u32 = 8;

#[derive(Clone)]
pub(crate) struct MatchPair {
    pub(crate) left: File,
    pub(crate) right: File,
    pub(crate) exact: bool,
    pub(crate) distance: u32,
}

pub(crate) fn hamming(left: u64, right: u64) -> u32 {
    (left ^ right).count_ones()
}

/// Content pairs are unordered and keyed by both hashes.
pub(crate) fn pair_key(left: &str, right: &str) -> String {
    if left < right {
        format!("{left}:{right}")
    } else {
        format!("{right}:{left}")
    }
}

fn comparable(left: &File, right: &File) -> bool {
    let (Some((left_width, left_height)), Some((right_width, right_height))) = (
        left.entry.details.resolution,
        right.entry.details.resolution,
    ) else {
        return false;
    };

    if left_height == 0 || right_height == 0 || right_width == 0 {
        return false;
    }

    let ratio = f64::from(left_width)
        / f64::from(left_height)
        / (f64::from(right_width) / f64::from(right_height));

    (0.85..=1.0 / 0.85).contains(&ratio)
}

struct Node {
    hash: u64,
    files: Vec<File>,
    children: BTreeMap<u32, usize>,
}

pub(crate) struct Matcher {
    limit: usize,
    exact: HashMap<String, File>,
    nodes: Vec<Node>,
    root: Option<usize>,
    rejected: HashSet<String>,
    pub(crate) pairs: Vec<MatchPair>,
}

impl Matcher {
    pub(crate) fn new(limit: usize, rejected: HashSet<String>) -> Self {
        Self {
            limit,
            exact: HashMap::new(),
            nodes: Vec::new(),
            root: None,
            rejected,
            pairs: Vec::new(),
        }
    }

    pub(crate) fn add(&mut self, file: File) {
        if self.pairs.len() >= self.limit {
            return;
        }

        let key = file.sha256.clone();

        if let Some(anchor) = self.exact.get(&key) {
            self.pairs.push(MatchPair {
                left: anchor.clone(),
                right: file,
                exact: true,
                distance: 0,
            });

            return;
        }

        self.exact.insert(key, file.clone());

        if file.entry.video {
            return;
        }

        let Some(visual) = file.visual.as_deref() else {
            return;
        };
        let Ok(hash) = u64::from_str_radix(visual, 16) else {
            return;
        };

        let mut pending = self.root.into_iter().collect::<Vec<_>>();

        while let Some(index) = pending.pop() {
            if self.pairs.len() >= self.limit {
                break;
            }

            let distance = hamming(hash, self.nodes[index].hash);

            if distance <= MAX_DISTANCE {
                for previous in &self.nodes[index].files {
                    if comparable(previous, &file)
                        && !self
                            .rejected
                            .contains(&pair_key(&previous.sha256, &file.sha256))
                    {
                        self.pairs.push(MatchPair {
                            left: previous.clone(),
                            right: file.clone(),
                            exact: false,
                            distance,
                        });
                    }

                    if self.pairs.len() >= self.limit {
                        break;
                    }
                }
            }

            for (edge, child) in &self.nodes[index].children {
                if (*edge).abs_diff(distance) <= MAX_DISTANCE {
                    pending.push(*child);
                }
            }
        }

        let Some(root) = self.root else {
            self.nodes.push(Node {
                hash,
                files: vec![file],
                children: BTreeMap::new(),
            });
            self.root = Some(0);

            return;
        };

        let mut index = root;

        loop {
            let distance = hamming(hash, self.nodes[index].hash);

            if distance == 0 {
                self.nodes[index].files.push(file);
                break;
            }

            match self.nodes[index].children.get(&distance).copied() {
                Some(child) => index = child,
                None => {
                    let inserted = self.nodes.len();

                    self.nodes.push(Node {
                        hash,
                        files: vec![file],
                        children: BTreeMap::new(),
                    });
                    self.nodes[index].children.insert(distance, inserted);

                    break;
                }
            }
        }
    }

    pub(crate) fn full(&self) -> bool {
        self.pairs.len() >= self.limit
    }
}

#[cfg(test)]
mod tests {
    use super::{Matcher, hamming, pair_key};
    use crate::catalog::{Entry, EntryDetails};
    use crate::duplicates::File;
    use std::{collections::HashSet, path::PathBuf};

    fn file(sha: &str, visual: Option<u64>, width: u32, height: u32) -> File {
        File {
            entry: Entry {
                native_id: Some(1),
                title: sha.into(),
                path: PathBuf::from("C:/Library/file"),
                video: false,
                demo: false,
                tags: Vec::new(),
                favorite: false,
                extension: "PNG".into(),
                characters: String::new(),
                duration: None,
                date_label: None,
                modified: None,
                details: EntryDetails {
                    order_position: None,
                    character_copyrights: Vec::new(),
                    filename: sha.into(),
                    relative_path: "file.png".into(),
                    artist: None,
                    copyrights: Vec::new(),
                    size: None,
                    resolution: Some((width, height)),
                    created_label: None,
                    ..Default::default()
                },
            },
            main: true,
            sha256: sha.into(),
            visual: visual.map(|value| format!("{value:016x}")),
        }
    }

    #[test]
    fn exact_groups_use_one_anchor() {
        let mut matcher = Matcher::new(10, HashSet::new());

        matcher.add(file("aa", None, 10, 10));
        matcher.add(file("aa", None, 10, 10));
        matcher.add(file("aa", None, 10, 10));

        assert_eq!(matcher.pairs.len(), 2);
        assert!(matcher.pairs.iter().all(|pair| pair.exact));
    }

    #[test]
    fn similar_images_respect_dimensions_and_distance() {
        let mut matcher = Matcher::new(10, HashSet::new());

        matcher.add(file("aa", Some(0), 100, 100));
        matcher.add(file("bb", Some(3), 100, 100));
        matcher.add(file("cc", Some(0), 100, 50));

        assert_eq!(matcher.pairs.len(), 1);
        assert_eq!(matcher.pairs[0].distance, 2);
    }

    #[test]
    fn rejected_content_pairs_are_suppressed() {
        let mut matcher = Matcher::new(10, HashSet::from([pair_key("aa", "bb")]));

        matcher.add(file("aa", Some(0), 100, 100));
        matcher.add(file("bb", Some(1), 100, 100));

        assert!(matcher.pairs.is_empty());
    }

    #[test]
    fn result_limit_is_enforced() {
        let mut matcher = Matcher::new(1, HashSet::new());

        matcher.add(file("aa", None, 10, 10));
        matcher.add(file("aa", None, 10, 10));
        matcher.add(file("aa", None, 10, 10));

        assert_eq!(matcher.pairs.len(), 1);
        assert!(matcher.full());
    }

    #[test]
    fn hamming_counts_differing_bits() {
        assert_eq!(hamming(0, 0b1011), 3);
    }
}
