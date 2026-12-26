// Prevents an additional console window on Windows in release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{ffi::OsString, path::PathBuf};

use gpui::{App, AppContext, WindowOptions, px, size};
use gpui_component::Root;

use nexa_appearance as appearance;
use nexa_catalog::{catalog, catalog_db, database};
use nexa_platform::{config, config::Mode, logging, single_instance};
use nexa_ui::{self as ui, window_state};
use nexa_util::i18n;

const USAGE: &str =
    "Usage: nexa [--dev | --production | --demo] [--preview <local media files...>]";

#[derive(Debug)]
struct Launch {
    mode: Mode,
    /// Session-only demo: dev paths, demo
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
    // Debug builds only: `--audit-update-window <phase>` opens the update window
    // with a fixed state (a third argument `en` selects English). Compiled out of release builds; touches no network,
    // feed or catalog.
    #[cfg(debug_assertions)]
    {
        let arguments: Vec<_> = std::env::args().collect();
        if arguments.get(1).map(String::as_str) == Some("--audit-update-window") {
            use nexa_updater::{HelperState, Phase};
            let phase = match arguments.get(2).map(String::as_str) {
                Some("verifying") => Phase::Verifying,
                Some("installing") => Phase::Installing,
                Some("restarting") => Phase::Restarting,
                Some("error") => Phase::Error,
                _ => Phase::Preparing,
            };
            if arguments.get(3).map(String::as_str) == Some("en") {
                nexa_util::i18n::apply(1);
            }

            let state =
                HelperState::audit_preview(phase, "3.6.0", "Mock message for the layout check");
            let _ = ui::run_update_window(state, nexa_platform::config::Theme::default());
            return;
        }
    }

    if !cfg!(debug_assertions) {
        let mut arguments = std::env::args_os().skip(1);

        if arguments.next().as_deref() == Some(std::ffi::OsStr::new("--nexa-update-ui")) {
            if let Some(session) = arguments.next() {
                nexa_updater::run_helper(session.into(), ui::run_update_window);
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

    // The demo opens no storage and does not register as the single instance.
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

    // Signals that the catalog is no longer being created or migrated.
    let (prepared, preparation) = std::sync::mpsc::channel();

    gpui_platform::application()
        .with_assets(ui::Assets)
        .run(move |cx: &mut App| {
            let store = if launch.demo {
                tracing::info!(
                    operation = "demo_session",
                    "Demo catalog used without opening the catalog database"
                );
                config::Store::in_memory(paths)
            } else {
                config::Store::load(paths)
            };
            let settings = store.config();
            gpui_component::init(cx);
            ui::init(cx);
            appearance::apply(settings.theme.index(), cx);
            i18n::apply(settings.locale.index());
            let catalog = if launch.demo {
                drop(prepared);
                ui::CatalogSource::Demo
            } else {
                ui::CatalogSource::Opening(open_catalog(launch.mode, &store, prepared))
            };
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let (window_bounds, display_id) =
                window_state::initial_bounds(window_state_path.as_deref(), cx);
            let opening = cx.open_window(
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
                        let mut gallery = ui::Gallery::new(
                            window,
                            cx,
                            env!("CARGO_PKG_VERSION"),
                            launch.mode,
                            store,
                            catalog,
                        );
                        gallery.start(launch.preview_paths, window, cx);
                        gallery
                    });
                    register_main_window(window);
                    ui::sync_window_icon(window);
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

            cx.spawn(async move |cx| {
                let opened = opening.await;

                cx.update(|cx| {
                    if let Err(error) = opened {
                        tracing::error!(%error, "Could not open the main window");
                        cx.quit();
                    }
                    cx.activate(true);
                });
            })
            .detach();
        });
    // Covers the titlebar close, Alt+F4 and every other quit path.
    window_state::save();
    // A window closed while the catalog was opening must not end the process
    // in the middle of a migration. An error means there is nothing to wait for.
    let _ = preparation.recv();
    tracing::info!("GPUI application stopped");
}

/// Creates or migrates the catalog and reads its first pages on a separate
/// thread, so the window can open first. `prepared` is signalled once the
/// database is no longer being changed.
fn open_catalog(
    mode: Mode,
    store: &config::Store,
    prepared: std::sync::mpsc::Sender<()>,
) -> async_channel::Receiver<catalog_db::Snapshot> {
    let paths = store.paths().clone();
    let config = store.config().clone();
    let (sender, receiver) = async_channel::bounded(1);

    let spawned = std::thread::Builder::new()
        .name("nexa-catalog-open".into())
        .spawn(move || {
            let started = std::time::Instant::now();
            // Create/migrate before any catalog access.
            let preparation = database::prepare(&paths.database);
            let _ = prepared.send(());
            let prepare_ms = started.elapsed().as_millis() as u64;

            let snapshot = match preparation {
                Ok(_) => catalog_db::load(mode, &paths, &config),
                Err(error) => {
                    tracing::error!(%error, "Catalog database could not be prepared");

                    catalog_db::Snapshot::empty(Some(error.to_string()))
                }
            };

            tracing::info!(
                operation = "startup",
                prepare_ms,
                load_ms = started.elapsed().as_millis() as u64 - prepare_ms,
                "Catalog opened"
            );
            let _ = sender.try_send(snapshot);
        });

    // The dropped sender makes the window report that the catalog did not open.
    if let Err(error) = spawned {
        tracing::error!(%error, "Catalog could not be opened");
    }

    receiver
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
