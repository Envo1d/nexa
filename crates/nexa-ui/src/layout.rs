// Exact sizing rules from MediaCollection.vue at the reference 13px root size.
pub(super) const GAP: f32 = 12.0;
pub(super) const LIST_ROW_HEIGHT: f32 = 56.0;
pub(super) const COLLECTION_INSET: f32 = 16.0;
pub(super) const TITLEBAR_HEIGHT: f32 = 52.0;
const GRID_PADDING: f32 = 3.9;
const MIN_CARD_WIDTH: f32 = 227.5;
const CARD_BODY_HEIGHT: f32 = 57.0;

pub(super) fn sidebar_width(viewport: f32) -> f32 {
    if viewport <= 1100.0 { 196.0 } else { 224.0 }
}

pub(super) fn full_duration(duration: Option<&str>) -> String {
    match duration {
        Some(value) if value.matches(':').count() == 1 => format!("00:{value}"),
        Some(value) => value.to_owned(),
        None => nexa_util::i18n::text("Недоступно").into(),
    }
}

pub(super) fn compact_date(date: Option<&str>) -> String {
    let Some(date) = date else {
        return nexa_util::i18n::text("Дата недоступна").into();
    };
    let Some((day, time)) = date.split_once(' ') else {
        return date.into();
    };
    let parts: Vec<_> = day.split('.').collect();
    let month = parts.get(1).and_then(|value| value.parse::<usize>().ok());
    let months = [
        nexa_util::i18n::text("янв."),
        nexa_util::i18n::text("февр."),
        nexa_util::i18n::text("мар."),
        nexa_util::i18n::text("апр."),
        nexa_util::i18n::text("мая"),
        nexa_util::i18n::text("июн."),
        nexa_util::i18n::text("июл."),
        nexa_util::i18n::text("авг."),
        nexa_util::i18n::text("сент."),
        nexa_util::i18n::text("окт."),
        nexa_util::i18n::text("нояб."),
        nexa_util::i18n::text("дек."),
    ];

    match month
        .and_then(|month| month.checked_sub(1))
        .and_then(|month| months.get(month))
    {
        Some(month) => format!("{} {month}, {time}", parts[0]),
        None => date.into(),
    }
}

#[derive(Clone, Copy)]
pub(super) struct CollectionLayout {
    pub columns: usize,
    pub card_width: f32,
    pub preview_height: f32,
    pub row_height: f32,
    /// Space below each row; list rows touch each other.
    pub row_gap: f32,
}

impl CollectionLayout {
    pub fn new(width: f32, list: bool) -> Self {
        let width = width.max(1.0);
        let columns = if list {
            1
        } else {
            ((width - GRID_PADDING + GAP) / (MIN_CARD_WIDTH + GAP))
                .floor()
                .max(1.0) as usize
        };
        let card_width = if list {
            width
        } else {
            ((width - GRID_PADDING - GAP * (columns - 1) as f32) / columns as f32).max(0.0)
        };
        let preview_height = (card_width - 2.0).max(0.0) * 9.0 / 16.0;
        let row_gap = if list { 0.0 } else { GAP };
        let row_height = if list {
            LIST_ROW_HEIGHT
        } else {
            preview_height + CARD_BODY_HEIGHT + 2.0 + row_gap
        };

        Self {
            columns,
            card_width,
            preview_height,
            row_height,
            row_gap,
        }
    }
}

#[cfg(test)]
mod tests;
