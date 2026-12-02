// The application release version: `version` in the `[workspace.package]` table
// of the root Cargo.toml, which `crates/nexa` inherits.
export function cargoVersion(cargoToml) {
  const table = cargoToml
    .split(/^(?=\[)/m)
    .find((section) => section.startsWith("[workspace.package]"));

  return table?.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
}
