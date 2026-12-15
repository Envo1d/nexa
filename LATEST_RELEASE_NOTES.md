## Highlights

The video player gets audio track and subtitle controls, and the Health and Dictionaries screens get faster cleanup tools.

- **Audio and subtitles in the player:** pick the audio track and subtitle track from the control bar, add a subtitle file and change how subtitles look.
- **Faster cleanup:** re-read metadata for many files at once on the Health screen and merge duplicate dictionary entries.

## Added

- Audio track menu in the video player. It appears when a video has more than one audio track, and Nexa remembers your choice separately for each file.
- Subtitle menu with the embedded and external subtitle tracks, "Выключены" (off) and "Add subtitle file…". Press J to cycle through the tracks.
- Subtitle style panel: three looks (plate, outline, shadow), three sizes, two positions (above the control bar or at the bottom of the picture) and a delay stepper from −60 s to +60 s in 0.1 s steps. The look applies to all videos; the delay applies only to the current file and starts at 0 for each file.
- Health: tick files, use "Select all" and press "Re-read metadata" to refresh the metadata of all of them at once.
- Dictionaries: merge one entry into another with "Merge into another entry…". Its files move to the target entry, a strip of previews shows the affected files, and you confirm before anything changes. Only characters of one copyright can be merged, and a merge cannot be undone.

## Fixed

- The close button on toasts could end up hidden behind the toast card, as it did on the update toast. It now stays visible while you hover it, even outside the card.
- The close button on the "Files distributed" toast looked transparent. It now has a solid fill and highlights on hover.

## Changed

- The video engine (cadence) was updated. It supports subtitle shadow and delay for any track and reads MKV files from disk less often.

## Notes

- Installed copies update through the usual feed. Your settings, catalog and data carry over unchanged. Saved themes load as before.
- Subtitle look settings are stored next to your other player settings. An older Nexa that reads the new player settings file falls back to the default player settings.
- FFmpeg libraries are still downloaded only with your consent, from a checksum-verified LGPL build. Without them videos play with the platform decoders as before.
