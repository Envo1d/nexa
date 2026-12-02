//! Update-feed signer for the GPUI release pipeline.
//!
//! Produces the same `<file>.sig` that the legacy signer CLI writes (minisign 0.9.1): a base64-encoded minisign signature box with the
//! untrusted comment `signature from tauri secret key` (a fixed string kept for byte compatibility), a prehashed (`ED`)
//! signature and the trusted comment `timestamp:<secs>\tfile:<name>`, followed
//! by `\tversion:<version>` when `--app-version` is given. Installed Nexa copies
//! verify it with `updater.pub` exactly as before.
//!
//! The private key is read from `--private-key-path`,
//! `NEXA_SIGNING_PRIVATE_KEY_PATH`, or `NEXA_SIGNING_PRIVATE_KEY` (key text,
//! or a path to it). The password comes from `--password`,
//! `NEXA_SIGNING_PRIVATE_KEY_PASSWORD` or `--no-password`; otherwise minisign
//! prompts for it. Key material and passwords are never printed.
//!
//! `nexa-sign generate` creates a new key pair (see `generate`).

mod generate;

use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use minisign::{SecretKey, SecretKeyBox};

const USAGE: &str = "Usage: nexa-sign [--private-key-path <key>] [--password <password> | --no-password] [--app-version <version>] <file>";
const UNTRUSTED_COMMENT: &str = "signature from tauri secret key";

#[derive(Debug, Default, PartialEq)]
struct Options {
    private_key_path: Option<PathBuf>,
    password: Option<String>,
    no_password: bool,
    app_version: Option<String>,
    file: Option<PathBuf>,
}

fn main() {
    let mut arguments = std::env::args_os().skip(1).peekable();

    let result = if arguments
        .next_if(|argument| argument == "generate")
        .is_some()
    {
        generate::run(arguments)
    } else {
        parse(arguments).and_then(run)
    };

    if let Err(error) = result {
        eprintln!("nexa-sign: {error}");
        std::process::exit(1);
    }
}

fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Options, String> {
    let mut options = Options::default();
    let mut arguments = arguments.into_iter();

    while let Some(argument) = arguments.next() {
        let mut value = |name: &str| {
            arguments
                .next()
                .ok_or_else(|| format!("{name} needs a value\n{USAGE}"))
        };

        match argument.to_str() {
            Some("--private-key-path" | "-f") => {
                options.private_key_path = Some(value("--private-key-path")?.into());
            }
            Some("--password" | "-p") => {
                options.password = Some(text(value("--password")?)?);
            }
            Some("--no-password") => options.no_password = true,
            Some("--app-version") => {
                options.app_version = Some(text(value("--app-version")?)?);
            }
            Some(flag) if flag.starts_with('-') => {
                return Err(format!("Unexpected argument: {flag}\n{USAGE}"));
            }
            _ if options.file.is_none() => options.file = Some(argument.into()),
            _ => return Err(format!("Only one file can be signed\n{USAGE}")),
        }
    }

    Ok(options)
}

fn text(value: OsString) -> Result<String, String> {
    value
        .into_string()
        .map_err(|_| "Arguments must be valid Unicode".to_owned())
}

fn run(options: Options) -> Result<(), String> {
    let file = options.file.clone().ok_or(USAGE)?;
    let key = private_key(&options)?;
    let password = if options.no_password {
        Some(String::new())
    } else {
        // A set but empty variable means "no password" (CI passes an empty
        // secret that way); only an unset variable lets minisign prompt.
        options
            .password
            .clone()
            .or_else(|| std::env::var("NEXA_SIGNING_PRIVATE_KEY_PASSWORD").ok())
    };
    let secret_key = secret_key(&key, password)?;
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_secs();
    let signature_path = sign_file(
        &secret_key,
        &file,
        options.app_version.as_deref(),
        timestamp,
    )?;

    println!("Signature written to {}", signature_path.display());

    Ok(())
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// Same precedence as the legacy signer CLI: an explicit key path, then the key path
/// variable, then the key variable (inline key text or a path to the key).
fn private_key(options: &Options) -> Result<String, String> {
    let path = options
        .private_key_path
        .clone()
        .or_else(|| env("NEXA_SIGNING_PRIVATE_KEY_PATH").map(PathBuf::from));

    if let Some(path) = path {
        return read_key(&path);
    }

    let value = env("NEXA_SIGNING_PRIVATE_KEY")
        .ok_or("No private key: set NEXA_SIGNING_PRIVATE_KEY(_PATH) or pass --private-key-path")?;
    let path = Path::new(value.trim());

    if path.is_file() {
        read_key(path)
    } else {
        Ok(value)
    }
}

fn read_key(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("Cannot read the private key file: {error}"))
}

/// Decodes the key text (base64 of a minisign secret key box) and
/// decrypts it; `None` lets minisign prompt for the password.
fn secret_key(encoded: &str, password: Option<String>) -> Result<SecretKey, String> {
    let decoded = STANDARD
        .decode(encoded.trim())
        .map_err(|_| "The private key is not valid base64")?;
    let decoded = String::from_utf8(decoded).map_err(|_| "The private key is not valid text")?;
    let key_box = SecretKeyBox::from_string(&decoded)
        .map_err(|error| format!("Invalid private key: {error}"))?;

    key_box
        .into_secret_key(password)
        .map_err(|error| format!("Cannot decrypt the private key: {error}"))
}

fn trusted_comment(
    file_name: &str,
    version: Option<&str>,
    timestamp: u64,
) -> Result<String, String> {
    let unsafe_text = |value: &str| value.contains(['\t', '\n', '\r']);

    if unsafe_text(file_name) {
        return Err(format!(
            "The file {file_name} cannot be signed because its name contains a tab or newline"
        ));
    }

    let mut comment = format!("timestamp:{timestamp}\tfile:{file_name}");

    if let Some(version) = version {
        if unsafe_text(version) {
            return Err(format!(
                "The app version {version} cannot be signed because it contains a tab or newline"
            ));
        }
        comment.push_str(&format!("\tversion:{version}"));
    }

    Ok(comment)
}

/// Writes `<file>.sig` beside the file and returns its path.
fn sign_file(
    secret_key: &SecretKey,
    file: &Path,
    version: Option<&str>,
    timestamp: u64,
) -> Result<PathBuf, String> {
    let file_name = file
        .file_name()
        .ok_or("The file to sign has no name")?
        .to_string_lossy()
        .into_owned();
    let comment = trusted_comment(&file_name, version, timestamp)?;
    let data = fs::File::open(file).map_err(|error| format!("Cannot open {file_name}: {error}"))?;
    let signature = minisign::sign(
        None,
        secret_key,
        data,
        Some(&comment),
        Some(UNTRUSTED_COMMENT),
    )
    .map_err(|error| format!("Failed to sign the file: {error}"))?;
    let encoded = STANDARD.encode(signature.to_string());
    let mut signature_path = file.as_os_str().to_owned();
    signature_path.push(".sig");
    let signature_path = PathBuf::from(signature_path);

    fs::write(&signature_path, encoded.as_bytes())
        .map_err(|error| format!("Failed to write the signature file: {error}"))?;

    Ok(signature_path)
}

#[cfg(test)]
mod tests;
