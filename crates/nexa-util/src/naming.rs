//! Stable shared domain name normalization and natural filename ordering.

use unicode_normalization::UnicodeNormalization;

/// Version 1: canonical decomposition, full default Unicode case folding, NFC.
/// Preserve punctuation/accents/internal spacing; trim surrounding whitespace.
pub fn name_key(value: &str) -> String {
    let value = value.trim();

    // For ASCII the full algorithm is exactly lowercasing. Name sorting calls
    // this twice per comparison, so the shortcut matters on large catalogs.
    if value.is_ascii() {
        return value.to_ascii_lowercase();
    }

    let decomposed: String = value.nfd().collect();
    caseless::default_case_fold_str(&decomposed).nfc().collect()
}

/// Reads a search term written as `name (copyright)`, the label of a
/// copyright-qualified character suggestion, into `(name key, copyright key)`
/// candidates. Names may themselves contain ` (`, so every split is returned.
pub fn qualified_name_keys(term: &str) -> Vec<(String, String)> {
    let term = term.trim();
    if !term.ends_with(')') {
        return Vec::new();
    }

    let inner_end = term.len() - 1;
    term.match_indices(" (")
        .filter_map(|(position, _)| {
            let name = term[..position].trim();
            let copyright = term[position + 2..inner_end].trim();

            (!name.is_empty() && !copyright.is_empty())
                .then(|| (name_key(name), name_key(copyright)))
        })
        .collect()
}

/// Natural, Unicode-insensitive filename ordering; directory prefixes do not affect names.
pub fn compare_names(a: &str, b: &str) -> std::cmp::Ordering {
    let a = name_key(a.rsplit(['/', '\\']).next().unwrap_or(a));

    let b = name_key(b.rsplit(['/', '\\']).next().unwrap_or(b));

    let mut a = a.as_str();

    let mut b = b.as_str();

    while !a.is_empty() && !b.is_empty() {
        let ac = a.chars().next().unwrap();

        let bc = b.chars().next().unwrap();

        if ac.is_ascii_digit() && bc.is_ascii_digit() {
            let an = a.bytes().take_while(u8::is_ascii_digit).count();

            let bn = b.bytes().take_while(u8::is_ascii_digit).count();

            let av = a[..an].trim_start_matches('0');

            let bv = b[..bn].trim_start_matches('0');

            let order = av.len().cmp(&bv.len()).then_with(|| av.cmp(bv));

            if !order.is_eq() {
                return order;
            }
            a = &a[an..];
            b = &b[bn..];
        } else {
            let order = ac.cmp(&bc);

            if !order.is_eq() {
                return order;
            }
            a = &a[ac.len_utf8()..];
            b = &b[bc.len_utf8()..];
        }
    }
    a.len().cmp(&b.len())
}

#[cfg(test)]
mod qualified_tests {
    use super::{name_key, qualified_name_keys};

    #[test]
    fn ascii_shortcut_matches_full_case_folding() {
        let ascii: String = (0_u8..128).map(char::from).collect();
        let folded: String = caseless::default_case_fold_str(&ascii);

        assert_eq!(ascii.to_ascii_lowercase(), folded);
        assert_eq!(name_key("  Clip_01 (A).MP4 "), "clip_01 (a).mp4");
        assert_eq!(name_key("Straße"), "strasse");
    }

    #[test]
    fn reads_every_name_and_copyright_split() {
        assert_eq!(
            qualified_name_keys(" Alice (Test 2) "),
            [("alice".to_owned(), "test 2".to_owned())]
        );
        assert_eq!(qualified_name_keys("Foo (x) (y)").len(), 2);
        assert!(qualified_name_keys("alice").is_empty());
        assert!(qualified_name_keys("alice ()").is_empty());
        assert!(qualified_name_keys("(test)").is_empty());
    }
}
