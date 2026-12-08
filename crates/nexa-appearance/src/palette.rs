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

            /// Value per theme: Midnight Violet, Arctic Blue, Forest, Aurora,
            /// Sunset, Mist.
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
    Background: [0x080910, 0x0b111b, 0x0d1512, 0x080f14, 0x140c12, 0xeaf0f5];
    /// Application shell base.
    Shell: [0x0b0b13, 0x0b111b, 0x0d1512, 0x080f14, 0x140c12, 0xeaf0f5];
    /// Cards, panels and dialogs.
    Surface: [0x141420, 0x141e2d, 0x18251e, 0x0f1a22, 0x201420, 0xffffff];
    /// Recessed wells inside a surface.
    SurfaceAlt: [0x10101a, 0x101825, 0x131e19, 0x0c151c, 0x1b101a, 0xf4f8fb];
    /// Popovers, menus and secondary buttons.
    SurfaceRaised: [0x1a1927, 0x1a283a, 0x1e2e25, 0x14232d, 0x2a1a28, 0xf4f8fb];
    /// Text inputs and selects.
    SurfaceInput: [0x1a1927, 0x1a283a, 0x1e2e25, 0x14232d, 0x2a1a28, 0xffffff];
    /// Hovered row or button.
    SurfaceHover: [0x242034, 0x22354c, 0x263c30, 0x1c343c, 0x3d2630, 0xdeebf6];
    /// Pressed or pinned control.
    SurfacePressed: [0x30263e, 0x29405b, 0x2d4839, 0x234349, 0x4e3038, 0xcfe0ef];
    /// Default border and divider.
    Line: [0x2b293b, 0x293b51, 0x2d4034, 0x213640, 0x3d2738, 0xd3dee8];
    /// Emphasised border and unchecked boxes.
    LineStrong: [0x514361, 0x47617f, 0x4c6855, 0x3d6270, 0x70465f, 0x95aabd];
    /// Scrollbar thumb.
    ScrollThumb: [0x4d4a5c, 0x4b586a, 0x4f5f56, 0x44555d, 0x5e4b58, 0xbbc3ca];
    /// Primary text.
    Text: [0xeeedf6, 0xe8f0fa, 0xe7f1ea, 0xe6f4f5, 0xf8ebef, 0x1d2936];
    /// Secondary text.
    Muted: [0xa39bb5, 0x9eafc5, 0xa2b5aa, 0x93aeb5, 0xbc9dab, 0x55687a];
    /// Tertiary text and placeholders.
    Subtle: [0x928aa3, 0x93a3b9, 0x97a99f, 0x88a2a9, 0xb092a0, 0x5f7183];
    /// Accent text, icons and focus ring.
    Accent: [0xa786ff, 0x75b7ff, 0x75c69a, 0x6fe0d2, 0xff9a85, 0x1f6596];
    /// Accent text on a soft accent fill.
    TextAccent: [0xd0b4fa, 0xb3d7ff, 0xb3e0c7, 0xb0eee6, 0xffc7bc, 0x17496e];
    /// Primary button gradient start.
    AccentFill: [0x7b43d9, 0x2460a7, 0x246344, 0x0f7c80, 0xb83e48, 0x216b9e];
    /// Primary button gradient end.
    AccentEnd: [0x6839ce, 0x1c4e8b, 0x1b5035, 0x5b3fb8, 0x8e2f78, 0x35558f];
    /// Hovered primary button.
    AccentHover: [0x8853e1, 0x3a70b0, 0x3a7357, 0x27898d, 0xbf515a, 0x1e608e];
    /// Content on an accent or danger fill.
    OnAccent: [0xffffff, 0xffffff, 0xffffff, 0xffffff, 0xffffff, 0xffffff];
    /// Selected chip, tab or menu row.
    AccentSoft: [0x2c2644, 0x24364f, 0x273f32, 0x1e3a3e, 0x442930, 0xdeebf6];
    /// Hovered soft accent.
    AccentSoftStrong: [0x372f56, 0x2b435f, 0x2e4c3c, 0x264a4c, 0x563438, 0xcde0f1];
    /// Border of an active or hovered control.
    AccentLine: [0x6d5aa4, 0x537fb1, 0x558a6c, 0x4c9490, 0xa86662, 0x709bbb];
    /// Success text and icons.
    Success: [0x8fd3ae, 0x8fd3ae, 0x8fd3ae, 0x8fd3ae, 0x8fd3ae, 0x276443];
    /// Destructive text and icons.
    Danger: [0xf292a7, 0xf292a7, 0xf292a7, 0xf292a7, 0xf292a7, 0xa13047];
    /// Destructive notice background.
    DangerBg: [0x382128, 0x382128, 0x382128, 0x382128, 0x382128, 0xfaeaec];
    /// Destructive notice border.
    DangerLine: [0x824254, 0x824254, 0x824254, 0x824254, 0x824254, 0xce9cab];
    /// Destructive button gradient start.
    DangerFill: [0xa53d5a, 0xa53d5a, 0xa53d5a, 0xa53d5a, 0xa53d5a, 0xa13047];
    /// Destructive button gradient end.
    DangerEnd: [0x85324b, 0x85324b, 0x85324b, 0x85324b, 0x85324b, 0x85324b];
    /// Hovered destructive button.
    DangerHover: [0xb74766, 0xb74766, 0xb74766, 0xb74766, 0xb74766, 0x8e2a3f];
    /// Warning text and icons.
    Warning: [0xefbc79, 0xefbc79, 0xefbc79, 0xefbc79, 0xefbc79, 0x85581b];
    /// Warning notice background.
    WarningBg: [0x33291c, 0x33291c, 0x33291c, 0x33291c, 0x33291c, 0xfcefdb];
    /// Warning notice border.
    WarningLine: [0x78603c, 0x78603c, 0x78603c, 0x78603c, 0x78603c, 0xc8a66c];
    /// Information text and icons.
    Info: [0x8bbbff, 0x8bbbff, 0x8bbbff, 0x8bbbff, 0x8bbbff, 0x285f9b];
    /// Information notice background.
    InfoBg: [0x152b46, 0x152b46, 0x152b46, 0x152b46, 0x152b46, 0xe6f1fc];
    /// Information notice border.
    InfoLine: [0x374f72, 0x374f72, 0x374f72, 0x374f72, 0x374f72, 0xa3bfdf];
    /// Copyright badge background.
    CopyrightBg: [0x382128, 0x382128, 0x382128, 0x382128, 0x382128, 0xfaeaec];
    /// Copyright badge border.
    CopyrightLine: [0x71333d, 0x71333d, 0x71333d, 0x71333d, 0x71333d, 0xdbb0bb];
    /// Copyright badge text.
    CopyrightText: [0xf0c2cd, 0xf0c2cd, 0xf0c2cd, 0xf0c2cd, 0xf0c2cd, 0x853249];
    /// Artist badge background.
    ArtistBg: [0x262544, 0x262544, 0x262544, 0x262544, 0x262544, 0xeeecff];
    /// Artist badge border.
    ArtistLine: [0x403e80, 0x403e80, 0x403e80, 0x403e80, 0x403e80, 0xbdb3e7];
    /// Artist badge text.
    ArtistText: [0xd6d1ff, 0xd6d1ff, 0xd6d1ff, 0xd6d1ff, 0xd6d1ff, 0x51408d];
    /// Character badge background.
    CharacterBg: [0x203b32, 0x203b32, 0x203b32, 0x203b32, 0x203b32, 0xe2f2e8];
    /// Character badge border.
    CharacterLine: [0x285b4a, 0x285b4a, 0x285b4a, 0x285b4a, 0x285b4a, 0xa2ccb2];
    /// Character badge text.
    CharacterText: [0xb0dfc7, 0xb0dfc7, 0xb0dfc7, 0xb0dfc7, 0xb0dfc7, 0x276443];
    /// Viewer stage behind media; dark in every theme.
    MediaBackdrop: [0x090a0e, 0x090a0e, 0x090a0e, 0x090a0e, 0x090a0e, 0x090a0e];
    /// Translucent chip or bar over media.
    MediaScrim: [0x0a0a12, 0x0a0a12, 0x0a0a12, 0x0a0a12, 0x0a0a12, 0x0a0a12];
    /// Hovered control over media.
    MediaHover: [0x30303e, 0x30303e, 0x30303e, 0x30303e, 0x30303e, 0x30303e];
    /// Content over media.
    OnMedia: [0xffffff, 0xffffff, 0xffffff, 0xffffff, 0xffffff, 0xffffff];
    /// Accent over media (favorite, progress).
    MediaAccent: [0xc9b2ff, 0x9ecdff, 0x9ed7b8, 0x9ae9e0, 0xffb8aa, 0xc9b2ff];
    /// Modal dimming layer.
    Backdrop: [0x05040c, 0x05040c, 0x05040c, 0x05040c, 0x05040c, 0x1e3250];
    /// Drop shadows.
    Shadow: [0x000000, 0x000000, 0x000000, 0x000000, 0x000000, 0x1e3250];
    /// Radial glow behind the shell.
    Glow: [0x7b43d9, 0x2460a7, 0x246344, 0x0f7c80, 0xb83e48, 0x216b9e];
}
