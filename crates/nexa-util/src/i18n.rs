use std::{
    collections::HashMap,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

// Backup/native workers must resolve messages in the same locale as the UI.
static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub(crate) fn resolve(preference: usize, system: &str) -> &'static str {
    match preference {
        1 => "en",
        2 => "ru",
        _ if system
            .split(['-', '_'])
            .next()
            .is_some_and(|tag| tag.eq_ignore_ascii_case("ru")) =>
        {
            "ru"
        }
        _ => "en",
    }
}

pub fn apply(preference: usize) -> &'static str {
    let mut name = [0_u16; 85];
    // SAFETY: Windows receives a live UTF-16 buffer and its exact length.
    let length = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut name) };
    let system = if length > 0 {
        String::from_utf16_lossy(&name[..length as usize - 1])
    } else {
        tracing::warn!(
            operation = "interface_preferences",
            "System locale unavailable; using English"
        );
        String::new()
    };
    let locale = resolve(preference, &system);
    ENGLISH.store(locale == "en", Ordering::Relaxed);
    gpui_component::set_locale(locale);

    locale
}

fn presentation() -> &'static HashMap<String, String> {
    static MESSAGES: OnceLock<HashMap<String, String>> = OnceLock::new();
    MESSAGES.get_or_init(|| {
        serde_json::from_str(include_str!("../locales/presentation.json"))
            .expect("bundled presentation translations are valid")
    })
}

/// A file count with the right grammatical number: "1 file", "5 files",
/// "1 файл", "2 файла", "5 файлов", "21 файл".
pub fn files(count: usize) -> String {
    if english() {
        return format!("{count} {}", if count == 1 { "file" } else { "files" });
    }

    let last_two = count % 100;
    let last = count % 10;
    let word = if (11..=14).contains(&last_two) {
        "файлов"
    } else if last == 1 {
        "файл"
    } else if (2..=4).contains(&last) {
        "файла"
    } else {
        "файлов"
    };

    format!("{count} {word}")
}

/// Only call at presentation boundaries. Metadata, search values and user input
/// never pass through this lookup. Existing GPUI Russian copy is the source text.
pub fn text(source: &str) -> &str {
    if english() {
        presentation()
            .get(source)
            .map(String::as_str)
            .unwrap_or(source)
    } else {
        source
    }
}

#[cfg(test)]
mod tests;
