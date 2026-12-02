use std::ffi::OsString;

use base64::{Engine, engine::general_purpose::STANDARD};
use minisign_verify::{PublicKey, Signature};

use super::{Options, UNTRUSTED_COMMENT, parse, secret_key, sign_file, trusted_comment};

const SECRET_KEY: &str = include_str!("fixtures/throwaway-secret-key.txt");
const PUBLIC_KEY: &str = include_str!("fixtures/throwaway-public-key.txt");
const FEED: &[u8] = include_bytes!("fixtures/releases.win-x64.json");
const TAURI_SIGNATURE: &str = include_str!("fixtures/releases.win-x64.json.tauri.sig");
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
fn tauri_signature_fixture_verifies_like_the_updater() {
    verify(FEED, TAURI_SIGNATURE).unwrap();
}

#[test]
fn signs_feeds_that_the_updater_verification_accepts() {
    let signature = sign_fixture(Some("2.16.2"), 1_796_045_739);

    verify(FEED, &signature).unwrap();
    assert!(verify(b"{\"Assets\":[1]}", &signature).is_err());
}

#[test]
fn matches_the_tauri_signature_layout_line_by_line() {
    let tauri = decode(TAURI_SIGNATURE);
    let timestamp: u64 = tauri
        .lines()
        .nth(2)
        .and_then(|line| line.strip_prefix("trusted comment: timestamp:"))
        .and_then(|rest| rest.split('\t').next())
        .unwrap()
        .parse()
        .unwrap();
    let ours = decode(&sign_fixture(Some("2.16.2"), timestamp));
    let tauri_lines: Vec<_> = tauri.lines().collect();
    let our_lines: Vec<_> = ours.lines().collect();
    let prefix = |line: &str| STANDARD.decode(line).unwrap()[..10].to_vec();

    assert_eq!(our_lines.len(), 4);
    assert_eq!(our_lines.len(), tauri_lines.len());
    assert!(ours.ends_with('\n') && tauri.ends_with('\n'));
    assert_eq!(
        our_lines[0],
        format!("untrusted comment: {UNTRUSTED_COMMENT}")
    );
    assert_eq!(our_lines[0], tauri_lines[0]);
    // Prehashed `ED` algorithm and the same key id; the signature bytes
    // themselves are hedged (randomized) by minisign, as in the Tauri CLI.
    assert_eq!(prefix(our_lines[1]), prefix(tauri_lines[1]));
    assert_eq!(&prefix(our_lines[1])[..2], b"ED");
    assert_eq!(our_lines[2], tauri_lines[2]);
    assert_eq!(
        our_lines[2],
        format!(
            "trusted comment: timestamp:{timestamp}\tfile:releases.win-x64.json\tversion:2.16.2"
        )
    );
    assert_eq!(STANDARD.decode(our_lines[3]).unwrap().len(), 64);
}

#[test]
fn signature_file_is_unpadded_base64_text_like_tauri() {
    let signature = sign_fixture(None, 42);

    assert!(!signature.ends_with('\n'));
    assert!(!TAURI_SIGNATURE.ends_with('\n'));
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
fn parses_the_tauri_signer_arguments_used_by_the_release_script() {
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
