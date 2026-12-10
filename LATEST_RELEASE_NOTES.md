## Highlights

This release makes character search respect the copyright you picked and fixes several small interface problems.

- **Exact character search:** choosing a character from the suggestions now shows only that character under that copyright.
- **No needless disk sync:** saving Settings no longer starts a disk synchronization unless the folder structure changed.

## Fixed

- Choosing "alice (test2)" from the search suggestions also showed files of "alice (test1)". The search chip now reads "alice (test2)" and results contain only that character from that copyright. This works everywhere you can search by character except Incoming: the Library, Favorites, replacement candidates, the demo catalog and the Dictionaries filter. Suggestions already applied are not offered again, while a same-named character from another copyright still is.
- The loader on the Scan button in Incoming did not spin while a scan was running. It spins now.
- Settings > Updates showed a coloured placeholder instead of the app icon when a new version was available. It now shows the app icon.
- The toast behind a close button (for example the update toast) showed through the button. The close button is now opaque.
- Saving Settings after changing only the theme or other non-folder options started a disk synchronization. It now starts only when the library path or the folder structure options change.

## Notes

- Installed copies update through the usual update feed. Settings, the catalog and your data carry over unchanged.
- Clicking a character in the Details panel now adds "name (copyright)" to the search, so it matches that character only. Incoming search is by file name and path and is unchanged.
