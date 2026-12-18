use nexa_catalog::catalog_db::LargeFile;

use super::{Kind, Rows, compact_size, threshold_label};

const MB: u64 = 1024 * 1024;

/// The media id of a fixture file: the number of its first letter.
fn id(name: &str) -> i64 {
    i64::from(name.as_bytes()[0])
}

fn file(name: &str, extension: &str, video: bool, megabytes: u64, accepted: bool) -> LargeFile {
    let mut entry = nexa_catalog::catalog::demo_entries().remove(0);
    entry.video = video;
    entry.extension = extension.to_uppercase();
    entry.details.filename = name.into();
    entry.path = std::path::PathBuf::from(format!("C:/Library/{name}"));

    LargeFile {
        entry,
        size: megabytes * MB,
        id: id(name),
        accepted,
    }
}

fn rows() -> Rows {
    let mut rows = Rows::default();
    rows.replace(vec![
        file("a.mp4", "mp4", true, 4800, false),
        file("b.mp4", "mp4", true, 2400, true),
        file("c.jpg", "jpg", false, 62, false),
        file("d.gif", "gif", false, 18, false),
        file("e.jpg", "jpg", false, 34, true),
    ]);

    rows
}

fn names(rows: &Rows) -> Vec<&str> {
    rows.visible
        .iter()
        .map(|&position| rows.files[position].entry.details.filename.as_str())
        .collect()
}

#[test]
fn the_pending_list_hides_accepted_files_and_keeps_the_size_order() {
    let rows = rows();

    assert_eq!(names(&rows), ["a.mp4", "c.jpg", "d.gif"]);
    assert_eq!(rows.counts(), [3, 1, 1, 1]);
    assert_eq!(rows.pending_count(), 3);
    assert_eq!(rows.accepted_count(), 2);
    assert_eq!(rows.pending_bytes(), (4800 + 62 + 18) * MB);
}

#[test]
fn the_accepted_tab_lists_only_accepted_files() {
    let mut rows = rows();

    rows.show_accepted(true);

    assert_eq!(names(&rows), ["b.mp4", "e.jpg"]);
    assert_eq!(rows.counts(), [2, 1, 1, 0]);
}

#[test]
fn type_filters_separate_videos_images_and_gif_files() {
    let mut rows = rows();

    rows.set_kind(Kind::Video);
    assert_eq!(names(&rows), ["a.mp4"]);
    rows.set_kind(Kind::Image);
    assert_eq!(names(&rows), ["c.jpg"]);
    rows.set_kind(Kind::Gif);
    assert_eq!(names(&rows), ["d.gif"]);
    rows.set_kind(Kind::All);
    assert_eq!(rows.visible.len(), 3);
}

#[test]
fn size_bars_compare_a_file_with_the_largest_of_its_own_group() {
    let rows = rows();

    assert_eq!(rows.max_video, 4800 * MB);
    assert_eq!(rows.max_other, 62 * MB);
}

#[test]
fn ticks_follow_the_shown_rows_only() {
    let mut rows = rows();
    rows.toggle(id("a.mp4"));
    rows.toggle(id("d.gif"));
    assert_eq!(rows.checked_bytes(), (4800 + 18) * MB);
    assert_eq!(rows.checked_videos(), 1);

    rows.toggle(id("d.gif"));
    assert_eq!(rows.checked.len(), 1);

    // Filtering away a ticked row drops its tick.
    rows.set_kind(Kind::Image);
    assert!(rows.checked.is_empty());

    // Switching tabs clears the ticks.
    rows.set_kind(Kind::All);
    rows.toggle(id("a.mp4"));
    rows.show_accepted(true);
    assert!(rows.checked.is_empty());
}

#[test]
fn a_new_listing_keeps_only_ticks_that_are_still_shown() {
    let mut rows = rows();
    rows.toggle(id("a.mp4"));
    rows.toggle(id("c.jpg"));

    rows.replace(vec![file("c.jpg", "jpg", false, 62, false)]);

    assert_eq!(rows.checked.len(), 1);
    assert!(rows.checked.contains(&id("c.jpg")));
}

#[test]
fn sizes_are_written_like_the_board() {
    assert_eq!(compact_size(4_800 * MB), "4,7 ГБ");
    assert_eq!(compact_size(910 * MB), "910 МБ");
    assert_eq!(compact_size(62 * MB), "62 МБ");
    assert_eq!(compact_size(512 * 1024), "512 КБ");
    assert_eq!(threshold_label(0), "0 КБ");
    assert_eq!(threshold_label(500), "500 МБ");
    assert_eq!(threshold_label(1024), "1 ГБ");
    assert_eq!(threshold_label(2048), "2 ГБ");
}
