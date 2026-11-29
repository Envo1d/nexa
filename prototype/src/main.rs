// Prevents an additional console window on Windows in release, like the reference.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod appearance;
mod catalog;
mod catalog_db;
mod config;
mod dialogs;
mod disk_sync;
mod duplicates;
mod health;
mod i18n;
mod indexing;
mod library_metadata;
mod logging;
mod media_files;
mod metadata_presets;
mod operations;
#[allow(dead_code)]
mod preview_cache;
mod replacement;
mod taxonomy;
mod thumbnails;
mod ui;
mod updater;

#[path = "../../src-tauri/src/naming.rs"]
mod naming;

#[path = "../../src-tauri/src/media_metadata.rs"]
#[allow(dead_code)]
mod media_metadata;
#[path = "../../src-tauri/src/media_thumbnail.rs"]
pub mod media_thumbnail;
#[cfg(windows)]
#[path = "../../src-tauri/src/windows_com.rs"]
mod windows_com;

use std::path::PathBuf;

use gpui::{App, AppContext, Application, Bounds, WindowBounds, WindowOptions, px, size};
use gpui_component::Root;

use config::Mode;

struct Launch {
    mode: Mode,
    preview_paths: Vec<PathBuf>,
}

fn parse_launch() -> Result<Launch, String> {
    let mut mode = None;
    let mut preview_paths = Vec::new();
    let mut arguments = std::env::args_os().skip(1);

    while let Some(argument) = arguments.next() {
        if argument == "--dev" {
            mode = Some(Mode::Dev);
        } else if argument == "--production" {
            mode = Some(Mode::Production);
        } else if argument == "--preview" {
            preview_paths = arguments
                .by_ref()
                .take(catalog::MAX_OPEN_FILES)
                .map(PathBuf::from)
                .collect();
            break;
        } else {
            return Err(format!(
                "Unexpected argument: {}",
                argument.to_string_lossy()
            ));
        }
    }

    Ok(Launch {
        mode: mode.unwrap_or_else(Mode::from_build),
        preview_paths,
    })
}

fn main() {
    if !cfg!(debug_assertions) {
        let mut arguments = std::env::args_os().skip(1);

        if arguments.next().as_deref() == Some(std::ffi::OsStr::new("--nexa-update-ui")) {
            if let Some(session) = arguments.next() {
                updater::run_helper(session.into());
            }

            return;
        }

        // Activation hooks must run before the window, configuration or SQLite.
        velopack::VelopackApp::build()
            .set_auto_apply_on_startup(false)
            .run();
    }

    let launch = match parse_launch() {
        Ok(launch) => launch,
        Err(error) => {
            eprintln!("{error}");
            eprintln!(
                "Usage: nexa-gpui-prototype [--dev | --production] [--preview <local media files...>]"
            );
            std::process::exit(2);
        }
    };

    let paths = match config::Paths::resolve(launch.mode) {
        Ok(paths) => paths,
        Err(error) => {
            eprintln!("Could not resolve application storage: {error}");
            std::process::exit(1);
        }
    };

    logging::init(launch.mode, &paths.logs);

    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        mode = launch.mode.label(),
        config_path = %paths.config.display(),
        database_path = %paths.database.display(),
        logs_path = %paths.logs.display(),
        "Starting GPUI application"
    );

    Application::new()
        .with_assets(ui::Assets)
        .run(move |cx: &mut App| {
            let store = config::Store::load(paths);
            let catalog_seed = catalog_db::load(launch.mode, store.paths(), store.config());
            let settings = store.config();
            gpui_component::init(cx);
            ui::init(cx);
            appearance::apply(settings.theme.index(), cx);
            i18n::apply(settings.locale.index());
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let result = cx.open_window(
                WindowOptions {
                    window_min_size: Some(size(px(960.0), px(600.0))),
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(1680.0), px(1000.0)),
                        cx,
                    ))),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some("Nexa · GPUI prototype".into()),
                        appears_transparent: true,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                move |window, cx| {
                    let view = cx.new(|cx| {
                        let mut gallery =
                            ui::Gallery::new(window, cx, launch.mode, store, catalog_seed);
                        gallery.preview_local_files(launch.preview_paths, window, cx);
                        gallery.auto_scan(cx);
                        gallery.start_cache_monitor(cx);
                        gallery.check_updates_on_startup(cx);
                        gallery
                    });
                    view.update(cx, |gallery, cx| gallery.request_disk_sync(cx));
                    cx.new(|cx| Root::new(view, window, cx))
                },
            );
            if let Err(error) = result {
                tracing::error!(%error, "Could not open prototype window");
                cx.quit();
            }
            cx.activate(true);
        });
    tracing::info!("GPUI application stopped");
}
