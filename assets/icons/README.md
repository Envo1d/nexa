# Nexa Icons

Every SVG glyph in this folder is an original Nexa drawing. The application
embeds them through `crates/nexa-ui/src/assets.rs`; no third-party icon bundle is shipped.

## Style

- 24x24 `viewBox`, `currentColor`, 2-pixel stroke, round caps and joins.
- Live area 3–21; outline circles use `r=9`, containers use 2.5–3 corner radii.
- Dots and small markers are filled circles; the play/pause transport controls
  and `viewer-heart-filled` are solid.
- Spinners (`loader`, `loader-circle`) are symmetric around the center so they
  can be rotated in place.

## Coverage

The set provides the paths of every `gpui_component::IconName` variant that the
gpui-component 0.5.1 widgets or the application request (for example
`chevron-down`, `window-close`, `panel-left-open`), plus the application's own
names (`nav-*`, `player-fullscreen*`, `viewer-heart-filled`, `folder-input`,
...). Before using another `IconName` variant, add its SVG here and list it in
`assets.rs`; the asset tests fail when a file is not embedded or an embedded
file does not render.

`nav-menu`, `nav-star` and `nav-settings` currently share their geometry with
`menu`, `star` and `settings`; `player-fullscreen*` share theirs with
`maximize`/`minimize`. They stay separate files so sidebar and player glyphs
can diverge without touching widget icons.
