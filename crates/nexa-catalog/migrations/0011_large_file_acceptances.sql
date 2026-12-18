-- Large files whose size the user accepted. A mark holds only while the media row
-- keeps the size and modification time recorded here.
CREATE TABLE large_file_acceptances (
    media_id INTEGER PRIMARY KEY REFERENCES media(id) ON DELETE CASCADE,
    size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
    file_modified_at INTEGER,
    accepted_at INTEGER NOT NULL
) STRICT;
