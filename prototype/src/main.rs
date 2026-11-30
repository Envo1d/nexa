// Prevents an additional console window on Windows in release, like the reference.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod appearance;
mod catalog;
mod catalog_db;
mod config;
mod database;
mod demo_assets;
mod dialogs;
mod disk_sync;
mod duplicates;
mod health;
mod i18n;
mod indexing;
mod library_metadata;
mod logging;
mod media_files;
#[allow(dead_code)]
mod media_metadata;
pub mod media_thumbnail;
mod metadata_presets;
mod naming;
mod operations;
#[allow(dead_code)]
mod preview_cache;
mod replacement;
mod single_instance;
mod taxonomy;
mod thumbnails;
mod ui;
mod updater;
mod window_state;
#[cfg(windows)]
mod windows_com;

use std::{ffi::OsString, path::PathBuf};

use gpui::{App, AppContext, Application, WindowOptions, px, size};
use gpui_component::Root;

use config::Mode;

const USAGE: &str =
    "Usage: nexa [--dev | --production | --demo] [--preview <local media files...>]";

#[derive(Debug)]
struct Launch {
    mode: Mode,
    /// Session-only demo matching the Tauri native demo: dev paths, demo
    /// catalog, no configuration or catalog storage and no background services.
    demo: bool,
    preview_paths: Vec<PathBuf>,
}

fn parse_launch(arguments: impl IntoIterator<Item = OsString>) -> Result<Launch, String> {
    let mut mode = None;
    let mut demo = false;
    let mut preview_paths = Vec::new();
    let mut arguments = arguments.into_iter();

    while let Some(argument) = arguments.next() {
        if argument == "--dev" {
            mode = Some(Mode::Dev);
        } else if argument == "--production" {
            mode = Some(Mode::Production);
        } else if argument == "--demo" {
            demo = true;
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

    let conflicts_with_production = demo && mode == Some(Mode::Production);

    if conflicts_with_production {
        return Err("--demo cannot be combined with --production".into());
    }

    let mode = if demo {
        Mode::Dev
    } else {
        mode.unwrap_or_else(Mode::from_build)
    };

    Ok(Launch {
        mode,
        demo,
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

    let launch = match parse_launch(std::env::args_os().skip(1)) {
        Ok(launch) => launch,
        Err(error) => {
            eprintln!("{error}");
            eprintln!("{USAGE}");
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

    logging::init(launch.mode, (!launch.demo).then_some(paths.logs.as_path()));

    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        mode = launch.mode.label(),
        demo = launch.demo,
        persistence = !launch.demo,
        config_path = %paths.config.display(),
        database_path = %paths.database.display(),
        logs_path = %paths.logs.display(),
        "Starting GPUI application"
    );

    // The native demo opens no storage and, like the Tauri demo, does not
    // register as the single instance.
    let _instance = if launch.demo {
        None
    } else {
        match single_instance::acquire(launch.mode) {
            single_instance::Startup::Primary(guard) => Some(guard),
            single_instance::Startup::Secondary => {
                tracing::info!("Repeated launch exited without opening the catalog");
                std::process::exit(0);
            }
        }
    };
    let window_state_path = (!launch.demo).then(|| paths.window_state());

    if let Some(path) = &window_state_path {
        window_state::enable(path.clone());
    }

    Application::new()
        .with_assets(ui::Assets)
        .run(move |cx: &mut App| {
            let (store, catalog_seed) = if launch.demo {
                tracing::info!(
                    operation = "demo_session",
                    "Demo catalog used without opening the catalog database"
                );
                (config::Store::in_memory(paths), None)
            } else {
                let store = config::Store::load(paths);
                // Reference startup: create/migrate before any catalog access.
                let catalog_seed = match database::prepare(&store.paths().database) {
                    Ok(_) => catalog_db::load(launch.mode, store.paths(), store.config()),
                    Err(error) => {
                        tracing::error!(%error, "Catalog database could not be prepared");

                        catalog_db::Snapshot::empty(Some(error.to_string()))
                    }
                };
                (store, Some(catalog_seed))
            };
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

            let (window_bounds, display_id) =
                window_state::initial_bounds(window_state_path.as_deref(), cx);
            let result = cx.open_window(
                WindowOptions {
                    window_min_size: Some(size(
                        px(window_state::MIN_WIDTH),
                        px(window_state::MIN_HEIGHT),
                    )),
                    window_bounds: Some(window_bounds),
                    display_id,
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some("Nexa".into()),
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
                        if !launch.demo {
                            gallery.auto_scan(cx);
                            gallery.start_cache_monitor(cx);
                            gallery.check_updates_on_startup(cx);
                        }
                        gallery
                    });
                    if !launch.demo {
                        view.update(cx, |gallery, cx| gallery.request_disk_sync(cx));
                    }
                    register_main_window(window);
                    cx.new(|cx| {
                        window_state::observe(window, cx);
                        cx.observe_window_bounds(window, |_, window, cx| {
                            window_state::observe(window, cx);
                        })
                        .detach();
                        Root::new(view, window, cx)
                    })
                },
            );
            if let Err(error) = result {
                tracing::error!(%error, "Could not open prototype window");
                cx.quit();
            }
            cx.activate(true);
        });
    // Covers the titlebar close, Alt+F4 and every other quit path.
    window_state::save();
    tracing::info!("GPUI application stopped");
}

/// Lets a repeated launch find and activate this window.
fn register_main_window(window: &gpui::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let handle = HasWindowHandle::window_handle(window).map(|handle| handle.as_raw());

    match handle {
        Ok(RawWindowHandle::Win32(handle)) => {
            single_instance::register_main_window(handle.hwnd.get());
        }
        _ => tracing::warn!("Main window handle unavailable for repeated launches"),
    }
}

#[cfg(test)]
mod tests {
    use std::{ffi::OsString, path::PathBuf};

    use super::{Mode, parse_launch};

    fn arguments(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn demo_uses_dev_paths_and_keeps_preview_files() {
        let launch = parse_launch(arguments(&["--demo", "--preview", "E:/a.mp4"])).unwrap();

        assert!(launch.demo);
        assert_eq!(launch.mode, Mode::Dev);
        assert_eq!(launch.preview_paths, vec![PathBuf::from("E:/a.mp4")]);

        let launch = parse_launch(arguments(&["--dev", "--demo"])).unwrap();
        assert!(launch.demo);
        assert_eq!(launch.mode, Mode::Dev);
    }

    #[test]
    fn demo_rejects_production_in_either_order() {
        for values in [["--demo", "--production"], ["--production", "--demo"]] {
            let error = parse_launch(arguments(&values)).unwrap_err();
            assert!(error.contains("--demo"));
        }
    }

    #[test]
    fn launch_without_demo_keeps_mode_selection() {
        let launch = parse_launch(arguments(&[])).unwrap();
        assert!(!launch.demo);
        assert_eq!(launch.mode, Mode::from_build());

        let launch = parse_launch(arguments(&["--production"])).unwrap();
        assert!(!launch.demo);
        assert_eq!(launch.mode, Mode::Production);

        assert!(parse_launch(arguments(&["--unknown"])).is_err());
    }
}
