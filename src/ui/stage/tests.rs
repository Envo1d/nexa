use super::{SearchChange, SearchState};

#[test]
fn draft_stays_separate_until_the_debounced_generation_applies() {
    let mut state = SearchState::default();
    let generation = match state.edit("batch") {
        SearchChange::Debounced(generation) => generation,
        other => panic!("expected debounce, got {other:?}"),
    };

    assert_eq!(state.draft, "batch");
    assert_eq!(state.applied, "");
    assert!(!state.apply(generation.wrapping_add(1), "stale"));
    assert!(state.apply(generation, "batch"));
    assert_eq!(state.applied, "batch");
}

#[test]
fn stale_debounce_results_are_ignored() {
    let mut state = SearchState::default();
    let first = match state.edit("first") {
        SearchChange::Debounced(generation) => generation,
        other => panic!("expected debounce, got {other:?}"),
    };
    let second = match state.edit("second") {
        SearchChange::Debounced(generation) => generation,
        other => panic!("expected debounce, got {other:?}"),
    };

    assert!(!state.apply(first, "first"));
    assert_eq!(state.applied, "");
    assert!(state.apply(second, " second "));
    assert_eq!(state.applied, "second");
}

#[test]
fn clearing_applies_immediately_and_cancels_pending_values() {
    let mut state = SearchState::default();
    let pending = match state.edit("queued") {
        SearchChange::Debounced(generation) => generation,
        other => panic!("expected debounce, got {other:?}"),
    };

    assert_eq!(state.clear(), SearchChange::Applied);
    assert_eq!(state.draft, "");
    assert_eq!(state.applied, "");
    assert!(!state.apply(pending, "queued"));
    assert_eq!(state.edit(""), SearchChange::Unchanged);
}

#[test]
fn trimmed_values_are_applied_and_unchanged_edits_do_not_reschedule() {
    let mut state = SearchState::default();
    let generation = match state.edit("  alpha  ") {
        SearchChange::Debounced(generation) => generation,
        other => panic!("expected debounce, got {other:?}"),
    };

    assert!(state.apply(generation, "  alpha  "));
    assert_eq!(state.applied, "alpha");
    assert_eq!(state.edit("  alpha  "), SearchChange::Unchanged);
}
