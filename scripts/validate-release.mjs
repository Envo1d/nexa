// Release version check for the GPUI build, adapted from the Tauri 2.x
// validate-release.mjs. `[workspace.package]` in the root Cargo.toml is the
// only version source; the Tauri package.json/tauri.conf.json are not read.
import { readFileSync } from "node:fs";

import { cargoVersion } from "./cargo-version.mjs";

const cargo = readFileSync(new URL("../Cargo.toml", import.meta.url), "utf8");

const version = cargoVersion(cargo);

if (!version) {
  throw new Error("Cargo.toml has no [workspace.package] version.");
}

if (
  process.env.GITHUB_REF_TYPE === "tag" &&
  process.env.GITHUB_REF_NAME !== `v${version}`
) {
  throw new Error(`Release tag must be v${version}.`);
}

console.log(`Release version validated: ${version}`);
