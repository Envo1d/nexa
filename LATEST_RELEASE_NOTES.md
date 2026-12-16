## Highlights

This release keeps the media viewer open while your library updates in the background.

- **No more sudden closing:** finishing disk synchronization no longer closes the file you are viewing.

## Fixed

- The viewer closed when disk synchronization finished, even if it had not touched the open file. It now stays open, and a video that was not moved keeps playing.
- If synchronization moves the open file, the viewer reopens it from its new location; a video starts again from the beginning. It closes if the file is no longer on disk.
- The window could stay in fullscreen after the viewer closed during a library update.

## Changed

- A file that no longer matches the current view, for example one removed from Favorites while you are viewing it, stays on screen until you close the viewer.

## Notes

- Installed copies update through the built-in updater. Settings, the catalog and your files carry over unchanged.
