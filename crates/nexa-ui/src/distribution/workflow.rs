/// Keep the current completion range intact when no next file exists: closing
/// commits that same range, whereas advancing consumes it into the position.
pub(super) fn advance_position(position: &mut usize, completed: usize, queue_len: usize) -> bool {
    let next = *position + completed;
    if next >= queue_len {
        return false;
    }

    *position = next;
    true
}

pub(super) fn distribution_moves(editing: bool, queue: &[usize], completed: usize) -> Vec<usize> {
    if editing {
        Vec::new()
    } else {
        queue[..completed].to_vec()
    }
}

/// The editable form, compared to detect input that closing would lose.
#[derive(Clone, Default, PartialEq)]
pub(super) struct Snapshot {
    pub(super) values: [Vec<String>; 3],
    pub(super) artist: String,
    pub(super) title: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Required {
    Artist,
    Title,
}

pub(super) fn missing_required(artist: &str, title: &str, needs_title: bool) -> Option<Required> {
    if artist.trim().is_empty() {
        Some(Required::Artist)
    } else if needs_title && title.trim().is_empty() {
        Some(Required::Title)
    } else {
        None
    }
}

/// Removes the file `offset` places after `position`. The last remaining file
/// cannot be removed, and already processed files are never touched.
pub(super) fn exclude_from_queue(queue: &mut Vec<usize>, position: usize, offset: usize) -> bool {
    let remaining = queue.len().saturating_sub(position);
    if remaining < 2 || offset >= remaining {
        return false;
    }

    queue.remove(position + offset);
    true
}

#[cfg(test)]
mod tests;
