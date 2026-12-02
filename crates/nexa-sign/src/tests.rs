use std::{ffi::OsString, path::Path};

use base64::{Engine, engine::general_purpose::STANDARD};
use minisign_verify::{PublicKey, Signature};

use super::{
    Options, UNTRUSTED_COMMENT,
    generate::{generate, output_directory},
    parse, secret_key, sign_file, trusted_comment,
};

const SECRET_KEY: &str = include_str!("fixtures/throwaway-secret-key.txt");
const PUBLIC_KEY: &str = include_str!("fixtures/throwaway-public-key.txt");
const FEED: &[u8] = include_bytes!("fixtures/releases.win-x64.json");
const REFERENCE_SIGNATURE: &str = include_str!("fixtures/releases.win-x64.json.reference.sig");
const PASSWORD: &str = "throwaway-pass";

fn decode(encoded: &str) -> String {
    String::from_utf8(STANDARD.decode(encoded.trim()).unwrap()).unwrap()
}

/// The steps of `updater::source::verify_feed`, with the throwaway key.
fn verify(bytes: &[u8], signature: &str) -> Result<(), minisign_verify::Error> {
    let public_key = PublicKey::decode(&decode(PUBLIC_KEY))?;
    let signature = Signature::decode(&decode(signature))?;

    public_key.verify(bytes, &signature, true)
}

fn sign_fixture(version: Option<&str>, timestamp: u64) -> String {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("releases.win-x64.json");
    std::fs::write(&file, FEED).unwrap();
    let key = secret_key(SECRET_KEY, Some(PASSWORD.into())).unwrap();

    let signature_path = sign_file(&key, &file, version, timestamp).unwrap();

    assert_eq!(
        signature_path,
        directory.path().join("releases.win-x64.json.sig")
    );
    std::fs::read_to_string(signature_path).unwrap()
}

#[test]
fn reference_signature_fixture_verifies_like_the_updater() {
    verify(FEED, REFERENCE_SIGNATURE).unwrap();
}

#[test]
fn signs_feeds_that_the_updater_verification_accepts() {
    let signature = sign_fixture(Some("2.16.2"), 1_796_045_739);

    verify(FEED, &signature).unwrap();
    assert!(verify(b"{\"Assets\":[1]}", &signature).is_err());
}

#[test]
fn matches_the_reference_signature_layout_line_by_line() {
    let reference = decode(REFERENCE_SIGNATURE);
    let timestamp: u64 = reference
        .lines()
        .nth(2)
        .and_then(|line| line.strip_prefix("trusted comment: timestamp:"))
        .and_then(|rest| rest.split('\t').next())
        .unwrap()
        .parse()
        .unwrap();
    let ours = decode(&sign_fixture(Some("2.16.2"), timestamp));
    let reference_lines: Vec<_> = reference.lines().collect();
    let our_lines: Vec<_> = ours.lines().collect();
    let prefix = |line: &str| STANDARD.decode(line).unwrap()[..10].to_vec();

    assert_eq!(our_lines.len(), 4);
    assert_eq!(our_lines.len(), reference_lines.len());
    assert!(ours.ends_with('\n') && reference.ends_with('\n'));
    assert_eq!(
        our_lines[0],
        format!("untrusted comment: {UNTRUSTED_COMMENT}")
    );
    assert_eq!(our_lines[0], reference_lines[0]);
    // Prehashed `ED` algorithm and the same key id; the signature bytes
    // themselves are hedged (randomized) by minisign, as in the legacy signer CLI.
    assert_eq!(prefix(our_lines[1]), prefix(reference_lines[1]));
    assert_eq!(&prefix(our_lines[1])[..2], b"ED");
    assert_eq!(our_lines[2], reference_lines[2]);
    assert_eq!(
        our_lines[2],
        format!(
            "trusted comment: timestamp:{timestamp}\tfile:releases.win-x64.json\tversion:2.16.2"
        )
    );
    assert_eq!(STANDARD.decode(our_lines[3]).unwrap().len(), 64);
}

#[test]
fn signature_file_is_unpadded_base64_text_like_the_reference() {
    let signature = sign_fixture(None, 42);

    assert!(!signature.ends_with('\n'));
    assert!(!REFERENCE_SIGNATURE.ends_with('\n'));
    assert!(
        decode(&signature).contains("trusted comment: timestamp:42\tfile:releases.win-x64.json\n")
    );
}

#[test]
fn rejects_a_wrong_password_and_malformed_keys() {
    assert!(secret_key(SECRET_KEY, Some("wrong".into())).is_err());
    assert!(secret_key("not base64!", Some(PASSWORD.into())).is_err());
    assert!(secret_key(&STANDARD.encode("garbage"), Some(PASSWORD.into())).is_err());
}

#[test]
fn trusted_comment_rejects_tabs_and_newlines() {
    assert_eq!(
        trusted_comment("feed.json", Some("1.2.3"), 7).unwrap(),
        "timestamp:7\tfile:feed.json\tversion:1.2.3"
    );
    assert!(trusted_comment("bad\tname", None, 7).is_err());
    assert!(trusted_comment("feed.json", Some("1\n2"), 7).is_err());
}

#[test]
fn parses_the_signer_arguments_used_by_the_release_script() {
    let arguments = ["-f", "key.txt", "--app-version", "2.16.2", "feed.json"].map(OsString::from);

    assert_eq!(
        parse(arguments).unwrap(),
        Options {
            private_key_path: Some("key.txt".into()),
            app_version: Some("2.16.2".into()),
            file: Some("feed.json".into()),
            ..Options::default()
        }
    );
    assert!(parse(["--unknown"].map(OsString::from)).is_err());
    assert!(parse(["a", "b"].map(OsString::from)).is_err());
    assert!(parse(["--password"].map(OsString::from)).is_err());
}

#[test]
fn generated_keys_sign_feeds_that_verify_with_the_generated_public_key() {
    let directory = tempfile::tempdir().unwrap();
    let files = generate(&directory.path().join("signing")).unwrap();
    let read = |path: &Path| std::fs::read_to_string(path).unwrap();
    let password = read(&files.password);
    let file = directory.path().join("releases.win-x64.json");
    std::fs::write(&file, FEED).unwrap();

    let key = secret_key(&read(&files.secret_key), Some(password.clone())).unwrap();
    let signature = read(&sign_file(&key, &file, Some("3.1.2"), 7).unwrap());
    let public_key = PublicKey::decode(&decode(&read(&files.public_key))).unwrap();
    let signature = Signature::decode(&decode(&signature)).unwrap();

    // `assert!` rather than `assert_eq!`: a failure must not print the password.
    assert!(password.len() >= 32);
    assert!(password.bytes().all(|byte| byte.is_ascii_graphic()));
    public_key.verify(FEED, &signature, true).unwrap();
    assert!(secret_key(&read(&files.secret_key), Some(String::new())).is_err());
}

#[test]
fn generation_never_overwrites_existing_files() {
    for name in ["updater.key", "updater.pub", "updater.password.txt"] {
        let directory = tempfile::tempdir().unwrap();
        let existing = directory.path().join(name);
        std::fs::write(&existing, "keep").unwrap();

        assert!(generate(directory.path()).is_err());
        assert_eq!(std::fs::read_to_string(existing).unwrap(), "keep");
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    }
}

#[test]
fn generate_accepts_only_an_output_directory() {
    let arguments = |values: &[&str]| output_directory(values.iter().map(OsString::from));

    assert_eq!(arguments(&[]).unwrap(), None);
    assert_eq!(
        arguments(&["--output-dir", "keys"]).unwrap(),
        Some("keys".into())
    );
    assert!(arguments(&["--output-dir"]).is_err());
    assert!(arguments(&["--force"]).is_err());
}
