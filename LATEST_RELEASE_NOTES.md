## Highlights

This release tidies up the collection view and fixes the dialogs opened from the comparison.

- **Cleaner collection:** no scrollbar and no loading message at the bottom.
- **Steady dialogs:** replacing or deleting a compared file no longer makes the window blink.

## Fixed

- The window blinked when you chose "Replace in Main Library…" in the comparison, and the comparison stayed visible behind the new dialog. Deleting a file from the comparison did the same. The new dialog now opens at once over a clean background.
- A scrollbar showed up in the Library, Favorites and Incoming. It is gone; scroll with the wheel or keyboard, and use the back-to-top button to return to the start.
- A "Reading saved file information…" bar appeared at the bottom while files loaded. It no longer appears; a failed load still shows the error with "Retry".

## Notes

- Installed copies update through the usual signed update. Settings, the catalog and your data carry over.
- If you go back to version 3.15 or earlier, it starts with default settings, and saving them there replaces your current ones.
