# nexa-sign test fixtures

Throwaway material generated only for compatibility tests on 2026-11-30 with
the legacy updater signer CLI (`generate --ci -p throwaway-pass`). It is not
Nexa's release key and signs nothing that is published.

- `throwaway-secret-key.txt` / `throwaway-public-key.txt`: the legacy key files
  (password `throwaway-pass`), renamed so the repository's `*.key` ignore rule
  does not drop them.
- `releases.win-x64.json`: a sample feed.
- `releases.win-x64.json.reference.sig`: its signature written by
  the legacy signer CLI (`sign -p throwaway-pass --app-version 2.16.2`).
