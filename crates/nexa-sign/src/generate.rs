//! `nexa-sign generate`: creates a password-encrypted update-signing key pair.
//!
//! Both key files use the text format the signer and the updater already read:
//! base64 of a minisign key box. Existing files are never overwritten, and
//! neither the secret key nor the password is ever printed.

use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use minisign::{KeyAlgorithm, KeyPair};

const USAGE: &str = "Usage: nexa-sign generate [--output-dir <directory>]";
const SECRET_KEY_FILE: &str = "updater.key";
const PUBLIC_KEY_FILE: &str = "updater.pub";
const PASSWORD_FILE: &str = "updater.password.txt";

#[derive(Debug)]
pub(super) struct GeneratedFiles {
    pub(super) secret_key: PathBuf,
    pub(super) public_key: PathBuf,
    pub(super) password: PathBuf,
}

pub(super) fn run(arguments: impl IntoIterator<Item = OsString>) -> Result<(), String> {
    let directory = match output_directory(arguments)? {
        Some(directory) => directory,
        None => default_directory()?,
    };
    let files = generate(&directory)?;

    println!("Secret key: {}", files.secret_key.display());
    println!("Public key: {}", files.public_key.display());
    println!("Password file: {}", files.password.display());

    Ok(())
}

pub(super) fn output_directory(
    arguments: impl IntoIterator<Item = OsString>,
) -> Result<Option<PathBuf>, String> {
    let mut directory = None;
    let mut arguments = arguments.into_iter();

    while let Some(argument) = arguments.next() {
        if argument.to_str() != Some("--output-dir") || directory.is_some() {
            return Err(format!("Unexpected argument\n{USAGE}"));
        }

        let value = arguments
            .next()
            .ok_or_else(|| format!("--output-dir needs a value\n{USAGE}"))?;
        directory = Some(PathBuf::from(value));
    }

    Ok(directory)
}

/// The directory `scripts/build-windows.ps1` reads the signing key from.
fn default_directory() -> Result<PathBuf, String> {
    let local_data = std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .ok_or("LOCALAPPDATA is not set; pass --output-dir")?;

    Ok(PathBuf::from(local_data).join("NexaNew").join("signing"))
}

pub(super) fn generate(directory: &Path) -> Result<GeneratedFiles, String> {
    let files = GeneratedFiles {
        secret_key: directory.join(SECRET_KEY_FILE),
        public_key: directory.join(PUBLIC_KEY_FILE),
        password: directory.join(PASSWORD_FILE),
    };

    for path in [&files.secret_key, &files.public_key, &files.password] {
        let exists = path
            .try_exists()
            .map_err(|error| format!("Cannot check {}: {error}", path.display()))?;

        if exists {
            return Err(format!("Refusing to overwrite {}", path.display()));
        }
    }

    let password = random_password()?;
    // Installed apps verify Ed25519 only; minisign defaults to SLH-DSA.
    let key_pair =
        KeyPair::generate_encrypted_keypair(KeyAlgorithm::Ed25519, Some(password.clone()))
            .map_err(|error| format!("Cannot generate the key pair: {error}"))?;
    let secret_key = key_pair
        .sk
        .to_box(None)
        .map_err(|error| format!("Cannot encode the secret key: {error}"))?;
    let public_key = key_pair
        .pk
        .to_box()
        .map_err(|error| format!("Cannot encode the public key: {error}"))?;

    fs::create_dir_all(directory)
        .map_err(|error| format!("Cannot create {}: {error}", directory.display()))?;

    // The password goes first, so an encrypted key never exists without it.
    write_new(&files.password, &password)?;
    write_new(
        &files.secret_key,
        &STANDARD.encode(secret_key.into_string()),
    )?;
    write_new(
        &files.public_key,
        &STANDARD.encode(public_key.into_string()),
    )?;

    Ok(files)
}

/// 40 base64 characters of a discarded key pair's public point. minisign draws
/// its seed from the operating system, so no separate random source is needed.
fn random_password() -> Result<String, String> {
    let discarded = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519)
        .map_err(|error| format!("Cannot generate a password: {error}"))?;
    let encoded = discarded
        .pk
        .to_box()
        .map_err(|error| format!("Cannot generate a password: {error}"))?
        .into_string();

    // The encoded key starts with the algorithm and key id; skip past both.
    encoded
        .lines()
        .nth(1)
        .and_then(|line| line.get(14..54))
        .map(str::to_owned)
        .ok_or_else(|| "Cannot generate a password: unexpected key encoding".to_owned())
}

fn write_new(path: &Path, contents: &str) -> Result<(), String> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut file| {
            file.write_all(contents.as_bytes())?;
            file.sync_all()
        })
        .map_err(|error| format!("Cannot write {}: {error}", path.display()))
}
