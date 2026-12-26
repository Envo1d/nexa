## Highlights

This release makes scanning and thumbnails quicker and fixes FFmpeg downloads that could hang.

- **Faster scanning:** details of new and changed files are read from several files at once.
- **Thumbnails where you are looking:** the cards on screen get their pictures first.

## Fixed

- A stalled FFmpeg download could hang forever and could not be cancelled. It now stops with an error.
- Compressing a damaged video could use more and more memory. It now keeps only the end of the error report.
- After fast scrolling, the cards on screen waited for thumbnails of cards you had already passed. They now go first.

## Changed

- Scanning reads details from up to four files at once. The gain depends on your disk and can be small on a hard drive.
- Up to four thumbnails are prepared at once instead of two.
- Thumbnails you saw recently stay in memory longer.
- Sorting by name and refreshing a long list take less work.
- The app is built with stronger optimization.

## Notes

- Installed copies update through the usual signed update. Settings, the catalog and your data carry over.
