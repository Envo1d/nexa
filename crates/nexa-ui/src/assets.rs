use std::borrow::Cow;
use std::io;

use gpui::{AssetSource, SharedString};

/// Embeds one original glyph from `assets/icons/` under the `icons/` path that
/// `gpui_component::IconName::path` and `Icon::path` resolve.
macro_rules! icon {
    ($name:literal) => {
        (
            concat!("icons/", $name, ".svg"),
            include_bytes!(concat!("../../../assets/icons/", $name, ".svg")) as &[u8],
        )
    };
}

// Nexa's own icon set: every glyph the application and the gpui-component
// widgets it uses request. No third-party icon bundle is embedded.
const ICONS: &[(&str, &[u8])] = &[
    icon!("arrow-down"),
    icon!("arrow-left"),
    icon!("arrow-right"),
    icon!("arrow-up"),
    icon!("arrow-up-down"),
    icon!("audio-lines"),
    icon!("asterisk"),
    icon!("calendar"),
    icon!("captions"),
    icon!("case-sensitive"),
    icon!("check"),
    icon!("chevron-down"),
    icon!("chevron-left"),
    icon!("chevron-right"),
    icon!("chevron-up"),
    icon!("chevrons-up-down"),
    icon!("circle-alert"),
    icon!("circle-check"),
    icon!("circle-x"),
    icon!("clock"),
    icon!("close"),
    icon!("copy"),
    icon!("copyright"),
    icon!("database"),
    icon!("download"),
    icon!("ellipsis"),
    icon!("external-link"),
    icon!("eye"),
    icon!("file-text"),
    icon!("files"),
    icon!("film"),
    icon!("folder"),
    icon!("funnel"),
    icon!("folder-input"),
    icon!("git-branch"),
    icon!("glasses"),
    icon!("hard-drive"),
    icon!("heart"),
    icon!("image"),
    icon!("inbox"),
    icon!("info"),
    icon!("inspector"),
    icon!("keyboard"),
    icon!("layout-grid"),
    icon!("list"),
    icon!("loader"),
    icon!("loader-circle"),
    icon!("locate-fixed"),
    icon!("maximize"),
    icon!("menu"),
    icon!("minimize"),
    icon!("minus"),
    icon!("move"),
    icon!("nav-menu"),
    icon!("nav-settings"),
    icon!("nav-star"),
    icon!("panel-bottom"),
    icon!("panel-bottom-open"),
    icon!("panel-left"),
    icon!("panel-left-close"),
    icon!("panel-left-open"),
    icon!("panel-right"),
    icon!("panel-right-close"),
    icon!("panel-right-open"),
    icon!("palette"),
    icon!("pause"),
    icon!("pen-tool"),
    icon!("play"),
    icon!("playback-speed"),
    icon!("player-fullscreen"),
    icon!("player-fullscreen-exit"),
    icon!("plus"),
    icon!("repeat"),
    icon!("replace"),
    icon!("resize-corner"),
    icon!("rotate-ccw"),
    icon!("scan"),
    icon!("search"),
    icon!("sliders-horizontal"),
    icon!("settings"),
    icon!("share-2"),
    icon!("sort-ascending"),
    icon!("sort-descending"),
    icon!("square"),
    icon!("star"),
    icon!("tag"),
    icon!("trash-2"),
    icon!("triangle-alert"),
    icon!("undo-2"),
    icon!("user"),
    icon!("user-round"),
    icon!("video"),
    icon!("viewer-heart-filled"),
    icon!("volume-1"),
    icon!("volume-2"),
    icon!("volume-x"),
    icon!("window-close"),
    icon!("window-maximize"),
    icon!("window-minimize"),
    icon!("window-restore"),
];

/// Embedded application icon for `img(...)`; the installed executable needs no
/// source tree. Kept outside `icons/`, which holds only SVG glyphs.
pub const APP_ICON: &str = "brand/nexa-icon.png";

/// Application icon for light themes; `APP_ICON` is the dark-theme icon.
pub const APP_ICON_LIGHT: &str = "brand/nexa-icon-light.png";

/// The application icon matching the selected theme.
pub fn app_icon() -> &'static str {
    if nexa_appearance::selected_is_light() {
        APP_ICON_LIGHT
    } else {
        APP_ICON
    }
}

const IMAGES: &[(&str, &[u8])] = &[
    (APP_ICON, include_bytes!("../../../assets/icon.png")),
    (
        APP_ICON_LIGHT,
        include_bytes!("../../../assets/icon-light.png"),
    ),
];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if path.is_empty() {
            return Ok(None);
        }

        let embedded = ICONS.iter().chain(IMAGES).find(|(name, _)| *name == path);

        match embedded {
            Some((_, bytes)) => Ok(Some(Cow::Borrowed(bytes))),
            None => Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("could not find asset at path \"{path}\""),
            )
            .into()),
        }
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        let assets = ICONS
            .iter()
            .chain(IMAGES)
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| SharedString::from(*name))
            .collect();

        Ok(assets)
    }
}

#[cfg(test)]
mod tests;
