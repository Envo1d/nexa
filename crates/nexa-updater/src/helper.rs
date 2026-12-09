//! Independent update process, ported from the removed reference updater.
//!
//! A copy of the executable runs outside the replaceable installation, shows
//! the GPUI update window, waits for the main process to commit the handoff,
//! then applies the package and reopens Nexa.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use velopack::{
    VelopackAsset,
    locator::{VelopackLocator, create_config_from_root_dir},
};

use super::session;
use nexa_platform::config::{Locale, Theme};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Preparing,
    Verifying,
    Installing,
    Restarting,
    Error,
}

#[derive(Clone)]
pub struct Snapshot {
    pub phase: Phase,
    pub version: String,
    pub message: String,
}

/// Shared between the update window and the worker thread (`update_snapshot`).
pub struct HelperState {
    directory: PathBuf,
    snapshot: Mutex<Snapshot>,
    started: AtomicBool,
    finished: AtomicBool,
}

impl HelperState {
    /// Debug builds only: a fixed state that never installs, so the update
    /// window can be inspected without a feed or a package.
    #[cfg(debug_assertions)]
    pub fn audit_preview(phase: Phase, version: &str, message: &str) -> Arc<Self> {
        tracing::warn!(
            operation = "update_window_preview",
            "Update window preview state created"
        );

        Arc::new(Self {
            directory: std::env::temp_dir(),
            snapshot: Mutex::new(Snapshot {
                phase,
                version: version.into(),
                message: message.into(),
            }),
            started: AtomicBool::new(true),
            finished: AtomicBool::new(false),
        })
    }

    fn status(&self, phase: Phase, message: &str) {
        let mut snapshot = self
            .snapshot
            .lock()
            .unwrap_or_else(|error| error.into_inner());

        snapshot.phase = phase;
        snapshot.message = message.into();
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    pub fn finished(&self) -> bool {
        self.finished.load(Ordering::SeqCst)
    }

    /// `update_ui_ready`: starts the installation once the window is visible.
    pub fn ready(self: &Arc<Self>) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }

        let state = self.clone();

        thread::spawn(move || {
            if let Err(error) = apply(&state) {
                if state.directory.join("commit.json").exists() {
                    tracing::error!(%error, "Independent update failed");
                } else {
                    // The parent process owns failed-handoff error reporting.
                    tracing::warn!(%error, "Independent update handoff rejected");
                }
                let _ = session::write(
                    &state.directory,
                    "launched.json",
                    &Err::<(), _>(error.clone()),
                );
                state.status(Phase::Error, &error);
                state.finished.store(true, Ordering::SeqCst);
            }
        });
    }
}

pub(super) fn start(
    asset: &VelopackAsset,
    locator: &VelopackLocator,
    logs: &Path,
    locale: Locale,
    theme: Theme,
) -> Result<(), String> {
    let root = logs.join("update-sessions");

    fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    cleanup_previous_sessions(&root);

    let temporary = tempfile::Builder::new()
        .prefix("helper-")
        .tempdir_in(&root)
        .map_err(|error| error.to_string())?;

    let directory = temporary.path();

    let mut installation = create_config_from_root_dir(locator.get_root_dir());

    installation.PackagesDir = locator.get_packages_dir();

    let request = session::Request {
        asset: asset.clone(),
        installation,
        logs: logs.into(),
        parent_pid: std::process::id(),
        locale,
        theme,
    };

    session::write(directory, "request.json", &request)?;

    // The helper executable must survive replacement of current/.
    let helper = directory.join("NexaUpdate.exe");

    fs::copy(
        std::env::current_exe().map_err(|error| error.to_string())?,
        &helper,
    )
    .map_err(|error| error.to_string())?;

    hidden_command(&helper)
        .arg("--nexa-update-ui")
        .arg(directory)
        .current_dir(directory)
        .spawn()
        .map_err(|error| error.to_string())?;

    let directory = temporary.keep();

    let launched = session::wait_for_launch(&directory, Duration::from_secs(45));

    if let Err(error) = launched {
        let _ = session::write(&directory, "cancel.json", &true);

        return Err(error);
    }

    if let Err(error) = session::write(&directory, "commit.json", &true) {
        let _ = session::write(&directory, "cancel.json", &true);

        return Err(error);
    }

    tracing::info!(version = %asset.Version, ?locale, ?theme, "Independent update window accepted handoff");

    Ok(())
}

fn cleanup_previous_sessions(root: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };

    for entry in entries.flatten() {
        let name = entry.file_name();

        let eligible = name.to_string_lossy().starts_with("helper-")
            && entry
                .file_type()
                .is_ok_and(|kind| kind.is_dir() && !kind.is_symlink());

        if eligible && entry.path().join("finished.json").is_file() {
            // Windows refuses to remove an executing helper. Completed sessions
            // are reclaimed on the next update, confined to this owned directory.
            if let Err(error) = fs::remove_dir_all(entry.path()) {
                tracing::debug!(%error, "Previous update session retained");
                // Retain the completion marker so the next update can retry cleanup.
                let _ = session::write(&entry.path(), "finished.json", &true);
            }
        }
    }
}

fn hidden_command(path: &Path) -> Command {
    let mut command = Command::new(path);

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }

    command
}

fn apply(state: &HelperState) -> Result<(), String> {
    let request: session::Request = session::read(&state.directory, "request.json")?;

    if state.directory.join("cancel.json").exists() {
        return Err(nexa_util::i18n::text(
            "Обновление отменено. Nexa остаётся открытой; повторите попытку из настроек.",
        )
        .into());
    }

    state.status(
        Phase::Verifying,
        nexa_util::i18n::text("Проверка загруженного пакета…"),
    );
    super::source::validate_asset(&request.asset).map_err(|error| error.to_string())?;

    let package = request
        .installation
        .PackagesDir
        .join(&request.asset.FileName);

    super::source::verify_package(&package, &request.asset).map_err(|_| {
        nexa_util::i18n::text(
            "Загруженный пакет не прошёл проверку. Повторите попытку из настроек Nexa.",
        )
        .to_owned()
    })?;

    let arguments = super::launch::arguments(
        &package,
        &request.installation.RootAppDir,
        &request.installation.PackagesDir,
        &request.logs.join("velopack-update.log"),
        request.parent_pid,
    );

    let mut updater = hidden_command(&request.installation.UpdateExePath)
        .args(arguments)
        .current_dir(&state.directory)
        .spawn()
        .map_err(|_| {
            nexa_util::i18n::text(
                "Не удалось запустить установку. Nexa остаётся открытой; повторите попытку из настроек.",
            )
            .to_owned()
        })?;

    // The worker is already waiting for the main PID. Require explicit consent
    // from that process before allowing it to close and release the file locks.
    let handoff = session::write(&state.directory, "launched.json", &Ok::<(), String>(()))
        .and_then(|()| session::await_commit(&state.directory, Duration::from_secs(60)));

    if let Err(error) = handoff {
        let _ = updater.kill();
        let _ = updater.wait();

        return Err(error);
    }

    tracing::info!(version = %request.asset.Version, "Applying update in independent helper");
    state.status(
        Phase::Installing,
        nexa_util::i18n::text("Закрытие Nexa и установка новой версии…"),
    );

    let status = updater.wait().map_err(|_| {
        nexa_util::i18n::text("Не удалось определить результат установки.").to_owned()
    })?;

    if !status.success() {
        return Err(nexa_util::i18n::text("Установка не выполнена. Посмотрите подробности в журналах NexaNew, затем откройте Nexa или запустите установщик.").into());
    }

    let manifest = request.installation.load_manifest().map_err(|_| {
        nexa_util::i18n::text(
            "Установка завершена, но установленную версию не удалось проверить. Запустите установщик Nexa.",
        )
        .to_owned()
    })?;

    if manifest.id != request.asset.PackageId
        || manifest.version.to_string() != request.asset.Version
    {
        return Err(nexa_util::i18n::text(
            "Установленная версия не соответствует обновлению. Запустите установщик Nexa.",
        )
        .into());
    }

    state.status(
        Phase::Restarting,
        nexa_util::i18n::text("Обновление установлено. Запуск Nexa…"),
    );
    tracing::info!(version = %request.asset.Version, "Update installed; restarting Nexa");

    hidden_command(
        &request
            .installation
            .CurrentBinaryDir
            .join(&manifest.main_exe),
    )
    .current_dir(&request.installation.RootAppDir)
    .spawn()
    .map_err(|_| {
        nexa_util::i18n::text(
            "Обновление установлено, но Nexa не удалось запустить. Откройте приложение через ярлык.",
        )
        .to_owned()
    })?;

    thread::sleep(Duration::from_millis(700));
    let _ = session::write(&state.directory, "finished.json", &true);
    tracing::info!("Independent update window closed");
    std::process::exit(0);
}

/// Entry point for `--nexa-update-ui <session>`. `open_window` shows the update
/// interface and returns once it closes; the application supplies it.
pub fn run(
    directory: PathBuf,
    open_window: impl FnOnce(Arc<HelperState>, Theme) -> Result<(), String>,
) {
    let Ok(request) = session::read::<session::Request>(&directory, "request.json") else {
        return;
    };

    nexa_platform::logging::init(nexa_platform::config::Mode::Production, Some(&request.logs));
    nexa_util::i18n::apply(request.locale.index());

    let state = Arc::new(HelperState {
        directory: directory.clone(),
        snapshot: Mutex::new(Snapshot {
            phase: Phase::Preparing,
            version: request.asset.Version.clone(),
            message: nexa_util::i18n::text("Подготовка обновления…").into(),
        }),
        started: AtomicBool::new(false),
        finished: AtomicBool::new(false),
    });

    let watchdog = state.clone();

    thread::spawn(move || {
        thread::sleep(Duration::from_secs(45));

        if !watchdog.started.swap(true, Ordering::SeqCst) {
            tracing::warn!("Update interface readiness timed out; main application remains open");
            watchdog.status(
                Phase::Error,
                nexa_util::i18n::text("Интерфейс обновления не загрузился. Закройте это окно и повторите попытку из настроек Nexa."),
            );
            watchdog.finished.store(true, Ordering::SeqCst);
        }
    });

    let opened = open_window(state, request.theme);

    if let Err(error) = opened {
        tracing::warn!(%error, "Could not create independent update window; parent owns error reporting");
        let _ = session::write(
            &directory,
            "launched.json",
            &Err::<(), _>(nexa_util::i18n::text(
                "Не удалось создать окно обновления. Nexa остаётся открытой.",
            )),
        );
    }

    let _ = session::write(&directory, "finished.json", &true);
    tracing::info!("Independent update window closed");
}
