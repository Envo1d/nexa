//! The single color store of the application. Every color used by the
//! interface is a [`Role`] with one value per theme; nothing outside this crate
//! may spell a color literal.

/// Number of themes, in the persisted `Theme` index order.
pub const THEMES: usize = 6;

macro_rules! roles {
    ($($(#[$doc:meta])* $role:ident: [$($value:literal),* $(,)?];)*) => {
        /// Semantic color role.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Role {
            $($(#[$doc])* $role,)*
        }

        impl Role {
            pub const ALL: &[Self] = &[$(Self::$role,)*];

            /// Value per theme: Midnight Violet, Mist, Aurora, Sunset, Amber,
            /// Sand.
            pub(crate) const fn values(self) -> [u32; THEMES] {
                match self {
                    $(Self::$role => [$($value),*],)*
                }
            }
        }
    };
}

roles! {
    /// Window backdrop behind the shell.
    Background: [0x080910, 0xeaf0f5, 0x080f14, 0x140c12, 0x130e08, 0xf4eee4];
    /// Application shell base.
    Shell: [0x0b0b13, 0xeaf0f5, 0x080f14, 0x140c12, 0x130e08, 0xf4eee4];
    /// Cards, panels and dialogs.
    Surface: [0x141420, 0xffffff, 0x0f1a22, 0x201420, 0x1e1710, 0xfffdf9];
    /// Recessed wells inside a surface.
    SurfaceAlt: [0x10101a, 0xf4f8fb, 0x0c151c, 0x1b101a, 0x19130c, 0xfaf5ec];
    /// Popovers, menus and secondary buttons.
    SurfaceRaised: [0x1a1927, 0xf4f8fb, 0x14232d, 0x2a1a28, 0x281e14, 0xfaf5ec];
    /// Text inputs and selects.
    SurfaceInput: [0x1a1927, 0xffffff, 0x14232d, 0x2a1a28, 0x281e14, 0xfffdf9];
    /// Hovered row or button.
    SurfaceHover: [0x242034, 0xdeebf6, 0x1c343c, 0x3d2630, 0x35291a, 0xefe5d3];
    /// Pressed or pinned control.
    SurfacePressed: [0x30263e, 0xcfe0ef, 0x234349, 0x4e3038, 0x443420, 0xe6d9c1];
    /// Default border and divider.
    Line: [0x2b293b, 0xd3dee8, 0x213640, 0x3d2738, 0x3a2d1e, 0xe2d7c3];
    /// Emphasised border and unchecked boxes.
    LineStrong: [0x514361, 0x95aabd, 0x3d6270, 0x70465f, 0x6b5435, 0xb5a388];
    /// Scrollbar thumb.
    ScrollThumb: [0x4d4a5c, 0xbbc3ca, 0x44555d, 0x5e4b58, 0x5a4b38, 0xcbbfa9];
    /// Primary text.
    Text: [0xeeedf6, 0x1d2936, 0xe6f4f5, 0xf8ebef, 0xf7eedf, 0x2a2118];
    /// Secondary text.
    Muted: [0xa39bb5, 0x55687a, 0x93aeb5, 0xbc9dab, 0xbba98e, 0x6e6050];
    /// Tertiary text and placeholders.
    Subtle: [0x928aa3, 0x5f7183, 0x88a2a9, 0xb092a0, 0xae9c82, 0x7a6b5a];
    /// Accent text, icons and focus ring.
    Accent: [0xa786ff, 0x1f6596, 0x6fe0d2, 0xff9a85, 0xf2be62, 0xa5471f];
    /// Accent text on a soft accent fill.
    TextAccent: [0xd0b4fa, 0x17496e, 0xb0eee6, 0xffc7bc, 0xf8dca2, 0x7a3315];
    /// Primary button gradient start.
    AccentFill: [0x8b4bea, 0x2a88b8, 0x0f7c80, 0xb83e48, 0xb87414, 0xc4682b];
    /// Primary button gradient end.
    AccentEnd: [0x3f5bd8, 0x6558c4, 0x5b3fb8, 0x8e2f78, 0xa63f1b, 0xa33e3a];
    /// Hovered primary button.
    AccentHover: [0x9a62ee, 0x2478a5, 0x27898d, 0xbf515a, 0xc9851f, 0xb05a22];
    /// Content on an accent or danger fill.
    OnAccent: [0xffffff, 0xffffff, 0xffffff, 0xffffff, 0xffffff, 0xffffff];
    /// Selected chip, tab or menu row.
    AccentSoft: [0x2c2644, 0xdeebf6, 0x1e3a3e, 0x442930, 0x3e2d14, 0xf3e1cf];
    /// Hovered soft accent.
    AccentSoftStrong: [0x372f56, 0xcde0f1, 0x264a4c, 0x563438, 0x4f3a18, 0xebd2b8];
    /// Border of an active or hovered control.
    AccentLine: [0x6d5aa4, 0x709bbb, 0x4c9490, 0xa86662, 0x9c7433, 0xc58a62];
    /// Success text and icons.
    Success: [0x8fd3ae, 0x276443, 0x8fd3ae, 0x8fd3ae, 0x8fd3ae, 0x276443];
    /// Destructive text and icons.
    Danger: [0xf292a7, 0xa13047, 0xf292a7, 0xf292a7, 0xf292a7, 0xa13047];
    /// Destructive notice background.
    DangerBg: [0x382128, 0xfaeaec, 0x382128, 0x382128, 0x382128, 0xfaeaec];
    /// Destructive notice border.
    DangerLine: [0x824254, 0xce9cab, 0x824254, 0x824254, 0x824254, 0xce9cab];
    /// Destructive button gradient start.
    DangerFill: [0xa53d5a, 0xa13047, 0xa53d5a, 0xa53d5a, 0xa53d5a, 0xa13047];
    /// Destructive button gradient end.
    DangerEnd: [0x85324b, 0x85324b, 0x85324b, 0x85324b, 0x85324b, 0x85324b];
    /// Hovered destructive button.
    DangerHover: [0xb74766, 0x8e2a3f, 0xb74766, 0xb74766, 0xb74766, 0x8e2a3f];
    /// Warning text and icons.
    Warning: [0xefbc79, 0x85581b, 0xefbc79, 0xefbc79, 0xefbc79, 0x85581b];
    /// Warning notice background.
    WarningBg: [0x33291c, 0xfcefdb, 0x33291c, 0x33291c, 0x33291c, 0xfcefdb];
    /// Warning notice border.
    WarningLine: [0x78603c, 0xc8a66c, 0x78603c, 0x78603c, 0x78603c, 0xc8a66c];
    /// Information text and icons.
    Info: [0x8bbbff, 0x285f9b, 0x8bbbff, 0x8bbbff, 0x8bbbff, 0x285f9b];
    /// Information notice background.
    InfoBg: [0x152b46, 0xe6f1fc, 0x152b46, 0x152b46, 0x152b46, 0xe6f1fc];
    /// Information notice border.
    InfoLine: [0x374f72, 0xa3bfdf, 0x374f72, 0x374f72, 0x374f72, 0xa3bfdf];
    /// Copyright badge background.
    CopyrightBg: [0x382128, 0xfaeaec, 0x382128, 0x382128, 0x382128, 0xfaeaec];
    /// Copyright badge border.
    CopyrightLine: [0x71333d, 0xdbb0bb, 0x71333d, 0x71333d, 0x71333d, 0xdbb0bb];
    /// Copyright badge text.
    CopyrightText: [0xf0c2cd, 0x853249, 0xf0c2cd, 0xf0c2cd, 0xf0c2cd, 0x853249];
    /// Artist badge background.
    ArtistBg: [0x262544, 0xeeecff, 0x262544, 0x262544, 0x262544, 0xeeecff];
    /// Artist badge border.
    ArtistLine: [0x403e80, 0xbdb3e7, 0x403e80, 0x403e80, 0x403e80, 0xbdb3e7];
    /// Artist badge text.
    ArtistText: [0xd6d1ff, 0x51408d, 0xd6d1ff, 0xd6d1ff, 0xd6d1ff, 0x51408d];
    /// Character badge background.
    CharacterBg: [0x203b32, 0xe2f2e8, 0x203b32, 0x203b32, 0x203b32, 0xe2f2e8];
    /// Character badge border.
    CharacterLine: [0x285b4a, 0xa2ccb2, 0x285b4a, 0x285b4a, 0x285b4a, 0xa2ccb2];
    /// Character badge text.
    CharacterText: [0xb0dfc7, 0x276443, 0xb0dfc7, 0xb0dfc7, 0xb0dfc7, 0x276443];
    /// Viewer stage behind media; dark in every theme.
    MediaBackdrop: [0x090a0e, 0x090a0e, 0x090a0e, 0x090a0e, 0x090a0e, 0x090a0e];
    /// Translucent chip or bar over media.
    MediaScrim: [0x0a0a12, 0x0a0a12, 0x0a0a12, 0x0a0a12, 0x0a0a12, 0x0a0a12];
    /// Hovered control over media.
    MediaHover: [0x30303e, 0x30303e, 0x30303e, 0x30303e, 0x30303e, 0x30303e];
    /// Content over media.
    OnMedia: [0xffffff, 0xffffff, 0xffffff, 0xffffff, 0xffffff, 0xffffff];
    /// Accent over media (favorite, progress).
    MediaAccent: [0xc9b2ff, 0xc9b2ff, 0x9ae9e0, 0xffb8aa, 0xf7d28f, 0xe9b88f];
    /// Modal dimming layer.
    Backdrop: [0x05040c, 0x1e3250, 0x05040c, 0x05040c, 0x05040c, 0x3a2a18];
    /// Drop shadows.
    Shadow: [0x000000, 0x1e3250, 0x000000, 0x000000, 0x000000, 0x3a2a18];
    /// Preview placeholder gradient 1, start; the same on every theme.
    Placeholder1From: [0x8d7ab5, 0x8d7ab5, 0x8d7ab5, 0x8d7ab5, 0x8d7ab5, 0x8d7ab5];
    /// Preview placeholder gradient 1, end.
    Placeholder1To: [0x2c4a5e, 0x2c4a5e, 0x2c4a5e, 0x2c4a5e, 0x2c4a5e, 0x2c4a5e];
    /// Preview placeholder gradient 2, start.
    Placeholder2From: [0xc77ba5, 0xc77ba5, 0xc77ba5, 0xc77ba5, 0xc77ba5, 0xc77ba5];
    /// Preview placeholder gradient 2, end.
    Placeholder2To: [0x3b2a55, 0x3b2a55, 0x3b2a55, 0x3b2a55, 0x3b2a55, 0x3b2a55];
    /// Preview placeholder gradient 3, start.
    Placeholder3From: [0x6f9a72, 0x6f9a72, 0x6f9a72, 0x6f9a72, 0x6f9a72, 0x6f9a72];
    /// Preview placeholder gradient 3, end.
    Placeholder3To: [0x1f3d2c, 0x1f3d2c, 0x1f3d2c, 0x1f3d2c, 0x1f3d2c, 0x1f3d2c];
    /// Preview placeholder gradient 4, start.
    Placeholder4From: [0xd3a57f, 0xd3a57f, 0xd3a57f, 0xd3a57f, 0xd3a57f, 0xd3a57f];
    /// Preview placeholder gradient 4, end.
    Placeholder4To: [0x3d4d66, 0x3d4d66, 0x3d4d66, 0x3d4d66, 0x3d4d66, 0x3d4d66];
    /// Preview placeholder gradient 5, start.
    Placeholder5From: [0x5fb3bd, 0x5fb3bd, 0x5fb3bd, 0x5fb3bd, 0x5fb3bd, 0x5fb3bd];
    /// Preview placeholder gradient 5, end.
    Placeholder5To: [0xc9b48c, 0xc9b48c, 0xc9b48c, 0xc9b48c, 0xc9b48c, 0xc9b48c];
    /// Preview placeholder gradient 6, start.
    Placeholder6From: [0x4d5a99, 0x4d5a99, 0x4d5a99, 0x4d5a99, 0x4d5a99, 0x4d5a99];
    /// Preview placeholder gradient 6, end.
    Placeholder6To: [0xc58a5c, 0xc58a5c, 0xc58a5c, 0xc58a5c, 0xc58a5c, 0xc58a5c];
    /// Radial glow behind the shell.
    Glow: [0x6e46e6, 0x216b9e, 0x2dbeb4, 0xdc5064, 0xe69632, 0xc4682b];
}
