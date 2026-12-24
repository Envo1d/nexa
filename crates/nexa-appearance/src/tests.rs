use std::path::Path;

use super::*;

fn luminance(color: u32) -> f32 {
    let channel = |shift: u32| {
        let value = ((color >> shift) & 0xff) as f32 / 255.0;
        if value <= 0.039_28 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };

    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

fn contrast(first: u32, second: u32) -> f32 {
    let (first, second) = (luminance(first), luminance(second));
    (first.max(second) + 0.05) / (first.min(second) + 0.05)
}

#[test]
fn fading_colors_run_from_one_theme_to_the_other() {
    assert_eq!(mix(0x102030, 0x50a0f0, 0.0), 0x102030);
    assert_eq!(mix(0x102030, 0x50a0f0, 0.5), 0x306090);
    assert_eq!(mix(0x102030, 0x50a0f0, 1.0), 0x50a0f0);
}

#[test]
fn text_stays_readable_on_window_materials() {
    for theme in 0..THEMES {
        for material in [Material::Acrylic, Material::Mica] {
            let [window, pane] = material_alphas(material, is_light(theme));
            // The material may blur anything behind the window.
            for behind in [0x000000, 0xffffff] {
                let shell = mix(behind, value_in(theme, Role::Surface), window);
                let raised = mix(shell, value_in(theme, Role::SurfaceRaised), pane);

                for surface in [shell, raised] {
                    let text = contrast(value_in(theme, Role::Text), surface);
                    let muted = contrast(value_in(theme, Role::Muted), surface);

                    assert!(text >= 4.5, "text on theme {theme} {material:?}: {text}");
                    assert!(muted >= 3.0, "muted on theme {theme} {material:?}: {muted}");
                }
            }
        }
    }
}

#[test]
fn text_stays_readable_on_every_theme() {
    let pairs = [
        (Role::Text, Role::Surface, 4.5),
        (Role::Text, Role::Shell, 4.5),
        (Role::Text, Role::SurfaceHover, 4.5),
        (Role::Muted, Role::Surface, 4.5),
        (Role::Muted, Role::SurfaceRaised, 4.5),
        (Role::Subtle, Role::Surface, 4.5),
        (Role::Accent, Role::Surface, 4.5),
        (Role::TextAccent, Role::AccentSoft, 4.5),
        (Role::OnAccent, Role::AccentEnd, 4.5),
        (Role::OnAccent, Role::DangerFill, 4.5),
        (Role::Danger, Role::Surface, 4.5),
        (Role::Warning, Role::Surface, 4.5),
        (Role::Success, Role::Surface, 4.5),
        (Role::CopyrightText, Role::CopyrightBg, 4.5),
        (Role::ArtistText, Role::ArtistBg, 4.5),
        (Role::CharacterText, Role::CharacterBg, 4.5),
    ];

    // The mockup's gradient starts (amber, sand, mist) are lighter than the
    // 4.5 ratio allows; their bold white labels still keep the large-text 3.0.
    let large_text = [(Role::OnAccent, Role::AccentFill, 3.0)];

    for theme in 0..THEMES {
        for (foreground, background, minimum) in pairs.into_iter().chain(large_text) {
            let ratio = contrast(value_in(theme, foreground), value_in(theme, background));
            assert!(
                ratio >= minimum,
                "theme {theme}: {foreground:?} on {background:?} is {ratio:.2}"
            );
        }
    }
}

#[test]
fn media_colors_do_not_depend_on_the_theme() {
    for role in [Role::MediaBackdrop, Role::MediaScrim, Role::OnMedia] {
        assert!(role.values().iter().all(|value| *value == role.values()[0]));
    }
}

#[test]
fn only_the_light_themes_soften_shadows() {
    SELECTED.set(MIST);
    assert_eq!(tint(Role::Shadow, 100), gpui::rgba(0x1e325028));
    SELECTED.set(SAND);
    assert_eq!(tint(Role::Shadow, 100), gpui::rgba(0x3a2a1828));
    SELECTED.set(0);
    assert_eq!(tint(Role::Shadow, 100), gpui::rgba(0x00000064));
}

/// The interface must take every color from the palette.
#[test]
fn interface_sources_contain_no_color_literals() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../nexa-ui/src");
    let mut pending = vec![root];
    let mut offenders = Vec::new();

    while let Some(path) = pending.pop() {
        if path.is_dir() {
            let entries = std::fs::read_dir(&path).expect("interface sources are readable");
            pending.extend(entries.map(|entry| entry.expect("directory entry").path()));
            continue;
        }

        let is_test = path.file_name().is_some_and(|name| name == "tests.rs");
        if is_test || path.extension().is_none_or(|extension| extension != "rs") {
            continue;
        }

        let source = std::fs::read_to_string(&path).expect("interface source is text");
        for (number, line) in source.lines().enumerate() {
            if has_color_literal(line) {
                offenders.push(format!("{}:{}", path.display(), number + 1));
            }
        }
    }

    assert!(offenders.is_empty(), "color literals: {offenders:#?}");
}

fn has_color_literal(line: &str) -> bool {
    let constructors = ["rgb(", "rgba(", "hsla(", "gpui::black()", "gpui::white()"];
    let calls_constructor = constructors.iter().any(|call| {
        line.match_indices(call).any(|(start, _)| {
            let previous = line[..start].chars().next_back();
            !previous.is_some_and(|c| c.is_alphanumeric() || c == '_')
        })
    });

    // Six or eight hex digits that are not a Windows HRESULT.
    let hex_color = line.match_indices("0x").any(|(start, _)| {
        let digits = line[start + 2..]
            .chars()
            .take_while(char::is_ascii_hexdigit)
            .count();
        (digits == 6 || digits == 8) && !line[start..].starts_with("0x8")
            || digits == 6 && line[start..].starts_with("0x8")
    });

    calls_constructor || hex_color
}

#[test]
fn detects_color_literals() {
    assert!(has_color_literal(".bg(rgb(0x141420))"));
    assert!(has_color_literal("const ACCENT: u32 = 0xa786ff;"));
    assert!(has_color_literal("let c = 0x8bbbff;"));
    assert!(!has_color_literal("HRESULT(0x80004003u32 as i32)"));
    assert!(!has_color_literal(".bg(paint(Role::Surface))"));
}

#[test]
fn only_mist_and_sand_are_light_themes() {
    let light: Vec<usize> = (0..THEMES).filter(|index| is_light_theme(*index)).collect();

    assert_eq!(light, [MIST, SAND]);
    // Out-of-range persisted indices clamp to the last theme, as `apply` does.
    assert_eq!(is_light_theme(usize::MAX), is_light_theme(THEMES - 1));
}
