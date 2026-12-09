// Adapted from the previous validate-velopack.mjs: the version comes from
// Cargo.toml and the key from updater.pub in the repository root.
import { createHash } from "node:crypto";
import { readFileSync, readdirSync } from "node:fs";
import { resolve, join } from "node:path";

import { cargoVersion } from "./cargo-version.mjs";
import { notesCheck } from "./release-notes.mjs";
import { verifyUpdateSignature } from "./verify-update-signature.mjs";

const directory = resolve(process.argv[2]);

// Cargo.toml is the release version source.
const cargo = readFileSync(new URL("../Cargo.toml", import.meta.url), "utf8");

const expectedVersion = cargoVersion(cargo);

const feedBytes = readFileSync(join(directory, "releases.win-x64.json"));

const signature = readFileSync(
  join(directory, "releases.win-x64.json.sig"),
  "utf8",
);

const publicKey = readFileSync(
  new URL("../updater.pub", import.meta.url),
  "utf8",
);

verifyUpdateSignature(feedBytes, signature, publicKey);

const feed = JSON.parse(feedBytes.toString("utf8"));

const entries = feed.Assets ?? feed.assets;

if (!Array.isArray(entries) || entries.length !== 1) {
  throw new Error("Publish exactly one full package per release.");
}

for (const entry of entries) {
  const asset = Object.fromEntries(
    Object.entries(entry).map(([key, value]) => [key.toLowerCase(), value]),
  );

  if (
    asset.packageid !== "Nexa" ||
    asset.version !== expectedVersion ||
    asset.type !== "Full"
  ) {
    throw new Error("Velopack identity, version or package type mismatch.");
  }

  if (!/^[A-Za-z0-9_.-]+-full\.nupkg$/.test(asset.filename)) {
    throw new Error("Unsafe package filename.");
  }

  // The notes live inside the signed feed; stable releases must have them.
  const check = notesCheck(asset.notesmarkdown, {
    prerelease: process.env.NEXA_RELEASE_PRERELEASE === "true",
  });

  if (check.error) throw new Error(check.error);
  if (check.warning) console.warn(`Warning: ${check.warning}`);

  const bytes = readFileSync(join(directory, asset.filename));

  const checksum = createHash("sha256").update(bytes).digest("hex");

  if (bytes.length !== asset.size || checksum !== asset.sha256?.toLowerCase()) {
    throw new Error("Package size or SHA-256 does not match feed.");
  }
}

if (!readdirSync(directory).some((name) => name.endsWith("-Setup.exe"))) {
  throw new Error("Missing Velopack Setup.exe.");
}

console.log(`Velopack artifacts validated: ${expectedVersion}`);
