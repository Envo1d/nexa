## Highlights

Nexa now finds the files that take the most space and compresses videos to AV1 or HEVC.

- **Large files:** see at a glance which videos and photos use the most disk space.
- **Video compression:** shrink videos inside Nexa and decide what to keep after checking the result.
- **Order by date:** renumber the selected files by their dates in a few clicks.

## Added

- A **Large files** screen that lists Library videos and photos above a size you choose: 100 MB to 5 GB for videos (500 MB by default) and 5 to 100 MB for photos (15 MB by default).
- **Size is fine** removes a file from the list and keeps it on the **Accepted** tab, from where **Return to list** brings it back. A file that changes on disk is checked again.
- Video compression from **Compress** and **Compress videos** on the Large files screen, and from **Compress video…** in the Library context menu.
- AV1 and HEVC at up to 720p, 1080p, 2K or 4K and 12, 24, 30, 60, 120 or your own number of frames per second, in MP4 or WebM.
- AV1 encoding on any processor, and graphics card encoding (AMD, NVIDIA, Intel) where your card supports it.
- A compression queue with progress and the time left, and a result review with **Compare frames**, **Replace original**, **Keep both** and **Delete result**. The original stays unchanged until you decide, and a replaced original goes to the Recycle Bin.
- Nexa asks before closing while a video is being compressed: **Keep compressing** or **Close and interrupt**.
- **Order by date…** in the Library context menu renumbers the selected files of a naming group by modified or created date, oldest or newest first.
- **Your own ffmpeg.exe** in Settings, as a fallback when no other FFmpeg fits.

## Changed

- The FFmpeg download now includes everything compression needs, not only the video decoder. If you installed the decoder earlier, press **Update** in Settings.
- For compression Nexa uses the FFmpeg installed on your system first, then the downloaded one, then the file you chose. Settings shows which one is in use.
- The downloaded FFmpeg has no software HEVC encoder (x265): HEVC needs a supporting graphics card, or your own GPL build with x265 added to PATH.
- Without FFmpeg the compress buttons are inactive and explain what to install.
- An application update cannot be installed while a video is being compressed.

## Notes

- Installed copies update through the usual signed update. Settings and your data carry over; the catalog is upgraded on first start to store the **Size is fine** marks.
- **Warning:** catalog backups made by earlier versions cannot be restored in this version. Export a new backup after updating.
- **Warning:** earlier versions cannot open the catalog after this upgrade.
