//! The toolbar popover with the technical filters.

mod chips;
mod labels;

pub(crate) use labels::{
    AGES, LENGTHS, ORIENTATIONS, RESOLUTIONS, SIZES, age_label, length_label, orientation_label,
    resolution_label, size_label,
};

use gpui::{
    App, BoxShadow, Context, Focusable, IntoElement, RenderOnce, WeakEntity, Window, div, point,
    prelude::*, px,
};
use gpui_component::{Selectable, popover::Popover};
use nexa_appearance::{Role, paint, tint};
use nexa_catalog::facets::{FORMATS, Facets};

use crate::{Gallery, MUTED, TEXT, toolbar::toolbar_button};

impl Gallery {
    /// Filter groups and table columns in use.
    pub(crate) fn active_filters(&self) -> usize {
        let columns = if self.stage {
            0
        } else {
            self.column_filters.active()
        };

        self.facets.active() + columns
    }

    pub(crate) fn facets_select(&self, narrow: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let gallery = cx.weak_entity();
        let open_gallery = gallery.clone();

        Popover::new("collection-facets")
            .appearance(false)
            .anchor(gpui::Anchor::TopRight)
            .open(self.facets_open)
            .on_open_change(move |open, _, cx| {
                let _ = open_gallery.update(cx, |this, cx| {
                    this.facets_open = *open;
                    cx.notify();
                });
            })
            .trigger(FacetsTrigger {
                active: self.active_filters(),
                open: self.facets_open,
                narrow,
            })
            .pt(px(2.0))
            .content(move |state, window, cx| {
                state.focus_handle(cx).focus(window, cx);

                let Some(entity) = gallery.upgrade() else {
                    return div().id("facets-unavailable").into_any_element();
                };
                let view = entity.read(cx);
                let (facets, active) = (view.facets, view.active_filters());

                panel(facets, active, &gallery)
                    .id("facet-options")
                    .track_focus(&state.focus_handle(cx))
                    .into_any_element()
            })
    }

    pub(crate) fn change_facets(
        &mut self,
        change: impl FnOnce(&mut Facets),
        cx: &mut Context<Self>,
    ) {
        change(&mut self.facets);
        tracing::debug!(
            operation = "collection_filters",
            active = self.facets.active(),
            "Technical filters changed"
        );
        self.refilter(true, cx);
        cx.notify();
    }
}

/// Forgets the technical filters and the table column filters.
fn reset(gallery: &WeakEntity<Gallery>, cx: &mut App) {
    let _ = gallery.update(cx, |this, cx| this.clear_filters(cx));
}

fn panel(facets: Facets, active: usize, gallery: &WeakEntity<Gallery>) -> gpui::Div {
    let text = nexa_util::i18n::text;

    let formats = FORMATS.iter().enumerate().map(|(group, (name, _))| {
        option(
            ("facet-format", group),
            name,
            facets.has_format(group),
            gallery,
            move |facets| facets.toggle_format(group),
        )
    });

    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .w(px(380.0))
        .p(px(16.0))
        .rounded(px(nexa_appearance::radius::LG))
        .border_1()
        .border_color(paint(Role::LineStrong))
        .bg(paint(Role::SurfaceRaised))
        .text_color(paint(TEXT))
        .shadow(vec![BoxShadow {
            color: tint(Role::Shadow, 0x8c).into(),
            offset: point(px(0.0), px(20.0)),
            blur_radius: px(56.0),
            spread_radius: px(0.0),
            inset: false,
        }])
        .child(group(
            text("Ориентация"),
            ORIENTATIONS.into_iter().enumerate().map(|(index, value)| {
                let label = orientation_label(value);
                let selected = facets.orientation == value;
                option(
                    ("facet-orientation", index),
                    label,
                    selected,
                    gallery,
                    move |facets| facets.orientation = value,
                )
            }),
        ))
        .child(group(
            text("Разрешение"),
            RESOLUTIONS.into_iter().enumerate().map(|(index, value)| {
                let label = resolution_label(value);
                let selected = facets.resolution == value;
                option(
                    ("facet-resolution", index),
                    label,
                    selected,
                    gallery,
                    move |facets| facets.resolution = value,
                )
            }),
        ))
        .child(group(
            text("Длительность видео"),
            LENGTHS.into_iter().enumerate().map(|(index, value)| {
                let label = length_label(value);
                let selected = facets.length == value;
                option(
                    ("facet-length", index),
                    label,
                    selected,
                    gallery,
                    move |facets| facets.length = value,
                )
            }),
        ))
        .child(group(
            text("Дата изменения"),
            AGES.into_iter().enumerate().map(|(index, value)| {
                let label = age_label(value);
                let selected = facets.age == value;
                option(
                    ("facet-age", index),
                    label,
                    selected,
                    gallery,
                    move |facets| facets.age = value,
                )
            }),
        ))
        .child(group(text("Формат"), formats))
        .child(div().h(px(1.0)).bg(paint(Role::Line)))
        .child(footer(active, gallery))
}

fn footer(active: usize, gallery: &WeakEntity<Gallery>) -> gpui::Div {
    let gallery = gallery.clone();
    let chosen =
        nexa_util::i18n::text("Выбрано групп: {count}").replace("{count}", &active.to_string());

    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .flex_1()
                .text_size(px(nexa_appearance::text::CAPTION))
                .text_color(paint(MUTED))
                .child(chosen),
        )
        .child(
            toolbar_button(
                "facets-reset",
                "rotate-ccw",
                nexa_util::i18n::text("Сбросить фильтры"),
                false,
                false,
            )
            .h(px(28.0))
            .px(px(10.0))
            .text_size(px(nexa_appearance::text::CAPTION))
            .on_click(move |_, _, cx| reset(&gallery, cx)),
        )
}

fn group(
    title: &'static str,
    options: impl Iterator<Item = crate::motion::MotionDiv>,
) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_size(px(nexa_appearance::text::CAPTION))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(paint(MUTED))
                .child(title),
        )
        .child(div().flex().flex_wrap().gap(px(6.0)).children(options))
}

fn option(
    id: (&'static str, usize),
    label: &'static str,
    selected: bool,
    gallery: &WeakEntity<Gallery>,
    apply: impl Fn(&mut Facets) + 'static,
) -> crate::motion::MotionDiv {
    let gallery = gallery.clone();

    crate::controls::chip(id, selected)
        .child(label)
        .on_click(move |_, _, cx| {
            let _ = gallery.update(cx, |this, cx| this.change_facets(&apply, cx));
        })
}

#[derive(IntoElement)]
struct FacetsTrigger {
    active: usize,
    open: bool,
    narrow: bool,
}

impl Selectable for FacetsTrigger {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for FacetsTrigger {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let name = nexa_util::i18n::text("Фильтры");
        let label = if self.active > 0 {
            format!("{name}: {}", self.active)
        } else {
            name.to_owned()
        };
        let lit = self.open || self.active > 0;
        let button = toolbar_button(
            "facets-trigger",
            "sliders-horizontal",
            &label,
            lit,
            self.narrow,
        );

        div()
            .relative()
            .child(button)
            .when(self.narrow && self.active > 0, |view| {
                view.child(badge(self.active))
            })
    }
}

/// Count over the icon of a button that has no label.
fn badge(count: usize) -> gpui::Div {
    div()
        .absolute()
        .top(px(2.0))
        .right(px(2.0))
        .flex()
        .items_center()
        .justify_center()
        .h(px(14.0))
        .min_w(px(14.0))
        .px(px(3.0))
        .rounded_full()
        .bg(paint(Role::Accent))
        .text_color(paint(Role::Background))
        .text_size(px(10.0))
        .line_height(px(14.0))
        .font_weight(gpui::FontWeight::BOLD)
        .child(count.to_string())
}
