// Release version check for the GPUI build, adapted from the root
// scripts/validate-release.mjs. The prototype's Cargo.toml is the only
// version source; the Tauri package.json/tauri.conf.json are not read.
import { readFileSync } from "node:fs";

const cargo = readFileSync(new URL("../Cargo.toml", import.meta.url), "utf8");

const version = cargo.match(
  /\[package\][\s\S]*?^version\s*=\s*"([^"]+)"/m,
)?.[1];

if (!version) {
  throw new Error("prototype/Cargo.toml has no package version.");
}

if (
  process.env.GITHUB_REF_TYPE === "tag" &&
  process.env.GITHUB_REF_NAME !== `v${version}`
) {
  throw new Error(`Release tag must be v${version}.`);
}

console.log(`Release version validated: ${version}`);
