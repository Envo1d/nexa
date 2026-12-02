//! Dictionary categories shared by catalog reads and the taxonomy editor.

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Category {
    Copyright,
    Artist,
    Character,
    Tag,
}

impl Category {
    pub const ALL: [Self; 4] = [Self::Copyright, Self::Artist, Self::Character, Self::Tag];

    /// Reference dictionary table for production catalog operations.
    pub fn table(self) -> &'static str {
        match self {
            Self::Copyright => "copyrights",
            Self::Artist => "artists",
            Self::Tag => "tags",
            Self::Character => "characters",
        }
    }

    /// Reference media relation used for linked-file counts.
    pub fn relation(self) -> &'static str {
        match self {
            Self::Copyright => {
                "m.id IN (SELECT media_id FROM media_copyrights WHERE copyright_id = d.id)"
            }
            Self::Artist => "m.artist_id = d.id",
            Self::Character => {
                "m.id IN (SELECT media_id FROM media_characters WHERE character_id = d.id)"
            }
            Self::Tag => "m.id IN (SELECT media_id FROM media_tags WHERE tag_id = d.id)",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Copyright => nexa_util::i18n::text("Произведения"),
            Self::Artist => nexa_util::i18n::text("Авторы"),
            Self::Character => nexa_util::i18n::text("Персонажи"),
            Self::Tag => nexa_util::i18n::text("Теги"),
        }
    }

    pub fn singular(self) -> &'static str {
        match self {
            Self::Copyright => nexa_util::i18n::text("Произведение"),
            Self::Artist => nexa_util::i18n::text("Автор"),
            Self::Character => nexa_util::i18n::text("Персонаж"),
            Self::Tag => nexa_util::i18n::text("Тег"),
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Copyright => "copyright",
            Self::Artist => "artist",
            Self::Character => "person",
            Self::Tag => "tag",
        }
    }

    /// `TagsPanel.vue` `.category-*` icon colors: `--copyright-text`,
    /// `--info`, `--character-text` and `--accent`.
    pub fn color(self) -> u32 {
        match self {
            Self::Copyright => 0xf0c2cd,
            Self::Artist => 0x8bbbff,
            Self::Character => 0xb0dfc7,
            Self::Tag => 0xa786ff,
        }
    }
}
