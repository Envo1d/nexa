## Highlights

Nexa stays responsive when a media disk stops answering, and Ctrl+Tab now switches between Main, Favorites and Stage.

- **Disk stalls no longer freeze the window:** a slow or sleeping drive no longer locks up the whole app.
- **Faster navigation:** Ctrl+Tab cycles through the main sections.

## Added

- Ctrl+Tab switches to the next section in the order Main, Favorites, Stage, and Ctrl+Shift+Tab goes back. The order wraps around. From Dictionaries, Health or Duplicates, Ctrl+Tab opens Main and Ctrl+Shift+Tab opens Stage. The shortcut does nothing while the viewer, Settings, a dialog, a menu or the comparison is open.
- A video that takes more than 4 seconds to open now shows "The disk is not responding. Waiting for the file…".

## Fixed

- The whole window could freeze when the disk holding a video stopped responding, for example a sleeping external drive. Closing the viewer or the comparison, switching the audio track and adding a subtitle file no longer wait on the disk.
- A video that could not be read for 15 seconds used to hang. It now stops with "The disk is not responding", and the same message appears if reading fails during playback.
- The update confirmation dialog showed no application icon. It now does.
- In the comparison, "Replace in Main Library…" opened with nothing selected. It now preselects the compared Main file and goes straight to the confirmation step.
- The "Done" summary after distributing files showed a stray divider under the last row. It is gone.
- Card previews did not follow the rounded corners of the card. The top corners of the picture are now clipped to match.

## Notes

- Installed copies update through the usual feed. Your settings, catalog and data carry over unchanged.
- A drive that stays unresponsive can still make a video wait until the drive answers or the 15-second limit passes. The rest of Nexa stays usable in the meantime.
