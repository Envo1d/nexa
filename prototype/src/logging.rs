use std::{fs::OpenOptions, path::Path, sync::Mutex};

use tracing_subscriber::fmt::writer::{BoxMakeWriter, MakeWriterExt};

use crate::config::Mode;

/// `None` keeps logs on stderr only, as the Tauri native demo does.
pub(crate) fn init(mode: Mode, directory: Option<&Path>) {
    let filename = match mode {
        Mode::Dev => "prototype.log",
        Mode::Production => "nexa-gpui.log",
    };
    let file = directory.and_then(|directory| {
        std::fs::create_dir_all(directory).ok().and_then(|()| {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(directory.join(filename))
                .ok()
        })
    });
    let writer = match file {
        Some(file) => BoxMakeWriter::new(Mutex::new(file).and(std::io::stderr)),
        None => BoxMakeWriter::new(std::io::stderr),
    };

    tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(writer)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "warn,nexa_gpui_prototype=info".into()),
        )
        .init();

    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!(operation = "panic", panic = %info, "Prototype panicked");
        previous(info);
    }));
}
