use std::path::{Path, PathBuf};

use super::{Available, Capabilities, RunError, Selection, select_programs};
use crate::encode::{Codec, Encoder};

fn capabilities(encoders: &[Encoder]) -> Capabilities {
    Capabilities {
        encoders: encoders
            .iter()
            .map(|&encoder| Available {
                encoder,
                ten_bit: true,
            })
            .collect(),
        gpl: encoders.contains(&Encoder::X265),
    }
}

/// Selects among `system`, `downloaded` and `chosen`; `None` cannot run.
fn selected(programs: [Option<&[Encoder]>; 3]) -> Selection {
    let names = ["system", "downloaded", "chosen"];
    let candidates: Vec<PathBuf> = names.iter().map(PathBuf::from).collect();

    select_programs(&candidates, |binary| {
        let position = names.iter().position(|name| Path::new(name) == binary);
        programs[position.unwrap()]
            .map(capabilities)
            .ok_or(RunError::TimedOut)
    })
}

#[test]
fn a_system_build_with_x265_wins_over_the_downloaded_one() {
    let selection = selected([
        Some(&[Encoder::SvtAv1, Encoder::X265]),
        Some(&[Encoder::SvtAv1]),
        None,
    ]);

    assert_eq!(selection.program(Codec::Av1), Some(Path::new("system")));
    assert_eq!(selection.program(Codec::Hevc), Some(Path::new("system")));
}

#[test]
fn an_unusable_system_program_gives_way_to_the_downloaded_one() {
    for system in [None, Some(&[][..])] {
        let selection = selected([system, Some(&[Encoder::SvtAv1]), None]);

        assert_eq!(selection.program(Codec::Av1), Some(Path::new("downloaded")));
        assert_eq!(selection.program(Codec::Hevc), None);
        assert!(selection.ran);
    }
}

#[test]
fn the_chosen_program_serves_only_what_the_others_cannot() {
    let selection = selected([
        Some(&[Encoder::SvtAv1]),
        Some(&[Encoder::SvtAv1]),
        Some(&[Encoder::SvtAv1, Encoder::X265]),
    ]);

    assert_eq!(selection.program(Codec::Av1), Some(Path::new("system")));
    assert_eq!(selection.program(Codec::Hevc), Some(Path::new("chosen")));
    assert_eq!(selection.encoders.len(), 2);
}

#[test]
fn nothing_is_selected_when_no_program_runs() {
    let selection = selected([None, None, None]);

    assert!(!selection.ran);
    assert_eq!(selection.reader(), None);
}
