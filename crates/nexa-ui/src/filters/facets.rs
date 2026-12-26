//! The toolbar popover with the technical filters.

use gpui::{
    App, BoxShadow, Context, Focusable, IntoElement, RenderOnce, WeakEntity, Window, div, point,
    prelude::*, px,
};
use gpui_component::{Selectable, popover::Popover};
use nexa_appearance::{Role, paint, tint};
use nexa_catalog::facets::{Age, FORMATS, Facets, Length, Orientation, Resolution};

use crate::{Gallery, MUTED, TEXT, shell::icon};

impl Gallery {
    pub(crate) fn facets_select(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let gallery = cx.weak_entity();
        let open_gallery = gallery.clone();

        Popover::new("collection-facets")
            .appearance(false)
            .open(self.facets_open)
            .on_open_change(move |open, _, cx| {
                let _ = open_gallery.update(cx, |this, cx| {
                    this.facets_open = *open;
                    cx.notify();
                });
            })
            .trigger(FacetsTrigger {
                active: self.facets.active(),
                open: self.facets_open,
            })
            .pt(px(2.0))
            .content(move |state, window, cx| {
                state.focus_handle(cx).focus(window, cx);

                let Some(entity) = gallery.upgrade() else {
                    return div().id("facets-unavailable").into_any_element();
                };
                let facets = entity.read(cx).facets;

                panel(facets, &gallery)
                    .id("facet-options")
                    .track_focus(&state.focus_handle(cx))
                    .into_any_element()
            })
    }

    fn change_facets(&mut self, change: impl FnOnce(&mut Facets), cx: &mut Context<Self>) {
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

fn panel(facets: Facets, gallery: &WeakEntity<Gallery>) -> gpui::Div {
    let text = nexa_util::i18n::text;
    let orientations = [
        (Orientation::Any, text("Любая")),
        (Orientation::Landscape, text("Горизонтальные")),
        (Orientation::Portrait, text("Вертикальные")),
        (Orientation::Square, text("Квадратные")),
    ];
    let resolutions = [
        (Resolution::Any, text("Любое")),
        (Resolution::BelowHd, "< 720p"),
        (Resolution::Hd, "720p+"),
        (Resolution::FullHd, "1080p+"),
        (Resolution::Qhd, "1440p+"),
        (Resolution::Uhd, "4K+"),
    ];
    let lengths = [
        (Length::Any, text("Любая")),
        (Length::UnderMinute, text("До 1 мин")),
        (Length::ToFiveMinutes, text("1–5 мин")),
        (Length::ToTwentyMinutes, text("5–20 мин")),
        (Length::Longer, text("От 20 мин")),
    ];
    let ages = [
        (Age::Any, text("Любая")),
        (Age::Week, text("7 дней")),
        (Age::Month, text("30 дней")),
        (Age::Year, text("Год")),
    ];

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
        .gap(px(10.0))
        .w(px(380.0))
        .p(px(12.0))
        .rounded(px(nexa_appearance::radius::MD))
        .border_1()
        .border_color(paint(Role::LineStrong))
        .bg(paint(Role::SurfaceRaised))
        .text_color(paint(TEXT))
        .shadow(vec![BoxShadow {
            color: tint(Role::Shadow, 0x80).into(),
            offset: point(px(0.0), px(10.0)),
            blur_radius: px(28.0),
            spread_radius: px(0.0),
            inset: false,
        }])
        .child(group(
            text("Ориентация"),
            orientations
                .into_iter()
                .enumerate()
                .map(|(index, (value, label))| {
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
            resolutions
                .into_iter()
                .enumerate()
                .map(|(index, (value, label))| {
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
            lengths
                .into_iter()
                .enumerate()
                .map(|(index, (value, label))| {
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
            ages.into_iter().enumerate().map(|(index, (value, label))| {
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
        .when(facets.active() > 0, |view| {
            let gallery = gallery.clone();

            view.child(
                crate::controls::chip("facets-reset", false)
                    .child(icon("close").size(px(12.0)))
                    .child(text("Сбросить фильтры"))
                    .on_click(move |_, _, cx| {
                        let _ = gallery.update(cx, |this, cx| {
                            this.change_facets(|facets| *facets = Facets::default(), cx)
                        });
                    }),
            )
        })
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
        let label = nexa_util::i18n::text("Фильтры");
        let label = if self.active > 0 {
            format!("{label}: {}", self.active)
        } else {
            label.to_owned()
        };

        crate::controls::chip("facets-trigger", self.open || self.active > 0).child(label)
    }
}
