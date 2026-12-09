// Shared by the release scripts. The update description is the tracked file
// LATEST_RELEASE_NOTES.md: it is overwritten for every release, packed into the
// signed Velopack feed (`NotesMarkdown`) and reused as the GitHub release body.
import { readFileSync } from "node:fs";

export const notesFile = "LATEST_RELEASE_NOTES.md";

const installNotice =
  "Download Nexa-win-x64-Setup.exe for a new installation. Installed Nexa updates itself from this release; settings, the catalog and media folders are kept.";

const testNotice =
  "Test build. Installed copies do not update to pre-releases; install it with Nexa-win-x64-Setup.exe on a test machine. Settings, the catalog and media folders are kept.";

export function readNotes(path = new URL(`../${notesFile}`, import.meta.url)) {
  return readFileSync(path, "utf8").replace(/\r\n/g, "\n").trim();
}

/** A stable release must carry notes; a pre-release only warns. */
export function notesCheck(notes, { prerelease }) {
  if (String(notes ?? "").trim()) return { error: null, warning: null };

  const message = `The signed feed has empty release notes; fill ${notesFile} before releasing.`;

  return prerelease
    ? { error: null, warning: message }
    : { error: message, warning: null };
}

/** GitHub release body: the notes first, then the install notice. */
export function releaseBody({ notes, prerelease }) {
  const notice = prerelease ? testNotice : installNotice;
  const text = String(notes ?? "").trim();

  return text ? `${text}\n\n---\n\n${notice}` : notice;
}
