use std::collections::BTreeSet;
use std::path::Path;

use gpui::{AssetSource, SharedString};
use gpui_component::{IconName, IconNamed};

use super::{Assets, ICONS};

#[test]
fn every_icon_is_a_visible_24px_current_color_svg() {
    let assets = Assets;
    let names = assets.list("icons/").unwrap();
    assert_eq!(names.len(), ICONS.len());

    for name in names {
        let bytes = assets.load(&name).unwrap().unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();
        assert!(text.contains(r#"viewBox="0 0 24 24""#), "{name}");
        assert!(text.contains("currentColor"), "{name}");

        let tree = resvg::usvg::Tree::from_data(&bytes, &resvg::usvg::Options::default()).unwrap();
        let size = tree.size().to_int_size();
        assert_eq!((size.width(), size.height()), (24, 24), "{name}");
        let mut pixels = resvg::tiny_skia::Pixmap::new(size.width(), size.height()).unwrap();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::identity(),
            &mut pixels.as_mut(),
        );

        assert!(
            pixels.pixels().iter().any(|pixel| pixel.alpha() > 0),
            "Empty SVG: {name}"
        );
    }
}

#[test]
fn every_svg_in_the_icon_folder_is_embedded() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/icons");
    let on_disk: BTreeSet<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".svg"))
        .map(|name| format!("icons/{name}"))
        .collect();
    let embedded: BTreeSet<String> = ICONS.iter().map(|(name, _)| name.to_string()).collect();

    assert_eq!(on_disk, embedded);
}

#[test]
fn component_icon_names_used_by_widgets_and_the_app_resolve() {
    // Variants referenced by the gpui-component 0.5.1 widgets plus the
    // application's own `IconName` uses.
    let names = [
        IconName::ArrowLeft,
        IconName::ArrowRight,
        IconName::Asterisk,
        IconName::Calendar,
        IconName::CaseSensitive,
        IconName::Check,
        IconName::ChevronDown,
        IconName::ChevronLeft,
        IconName::ChevronRight,
        IconName::ChevronUp,
        IconName::ChevronsUpDown,
        IconName::CircleCheck,
        IconName::CircleX,
        IconName::Close,
        IconName::Copy,
        IconName::Ellipsis,
        IconName::ExternalLink,
        IconName::Eye,
        IconName::Folder,
        IconName::Heart,
        IconName::Inbox,
        IconName::Info,
        IconName::Inspector,
        IconName::Loader,
        IconName::LoaderCircle,
        IconName::Maximize,
        IconName::Menu,
        IconName::Minimize,
        IconName::Minus,
        IconName::PanelBottom,
        IconName::PanelBottomOpen,
        IconName::PanelLeft,
        IconName::PanelLeftClose,
        IconName::PanelLeftOpen,
        IconName::PanelRight,
        IconName::PanelRightClose,
        IconName::PanelRightOpen,
        IconName::Plus,
        IconName::Replace,
        IconName::ResizeCorner,
        IconName::Search,
        IconName::Settings,
        IconName::SortAscending,
        IconName::SortDescending,
        IconName::Star,
        IconName::TriangleAlert,
        IconName::Undo2,
        IconName::User,
        IconName::WindowClose,
        IconName::WindowMaximize,
        IconName::WindowMinimize,
        IconName::WindowRestore,
    ];
    for name in names {
        let path = name.path();
        assert!(Assets.load(&path).unwrap().is_some(), "{path}");
    }
}

#[test]
fn application_icon_paths_resolve() {
    for name in [
        "arrow-up",
        "arrow-up-down",
        "circle-alert",
        "clock",
        "copyright",
        "database",
        "download",
        "file-text",
        "files",
        "film",
        "folder-input",
        "git-branch",
        "image",
        "keyboard",
        "layout-grid",
        "list",
        "nav-menu",
        "nav-settings",
        "nav-star",
        "palette",
        "pause",
        "pen-tool",
        "play",
        "playback-speed",
        "player-fullscreen",
        "player-fullscreen-exit",
        "repeat",
        "rotate-ccw",
        "scan",
        "share-2",
        "square",
        "tag",
        "trash-2",
        "user-round",
        "video",
        "viewer-heart-filled",
        "volume-1",
        "volume-2",
        "volume-x",
    ] {
        let path = format!("icons/{name}.svg");
        assert!(Assets.load(&path).unwrap().is_some(), "{path}");
        assert!(
            Assets
                .list(&path)
                .unwrap()
                .contains(&SharedString::from(path))
        );
    }
    assert!(Assets.load("").unwrap().is_none());
    assert!(Assets.load("icons/does-not-exist.svg").is_err());
    assert!(Assets.list("unrelated/").unwrap().is_empty());
}

#[test]
fn application_icon_is_embedded_png_and_not_parsed_as_a_uri() {
    for path in [super::APP_ICON, super::APP_ICON_LIGHT] {
        application_icon_asset_is_valid(path);
    }
}

#[test]
fn light_and_dark_application_icons_differ() {
    let dark = Assets.load(super::APP_ICON).unwrap().unwrap();
    let light = Assets.load(super::APP_ICON_LIGHT).unwrap().unwrap();

    assert_ne!(dark, light);
}

fn application_icon_asset_is_valid(path: &'static str) {
    let bytes = Assets.load(path).unwrap().unwrap();

    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(image::load_from_memory(&bytes).is_ok());
    // GPUI treats strings that parse as URIs as network images.
    let source = gpui::ImageSource::from(path);
    assert!(matches!(
        source,
        gpui::ImageSource::Resource(gpui::Resource::Embedded(_))
    ));
}
