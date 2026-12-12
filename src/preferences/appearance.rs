use ai_translator::settings::{Appearance, FontChoice, Material};
use gpui::{App, AppContext, Context, Entity, Window, div, prelude::*, px};
use gpui_component::{
    ActiveTheme, IndexPath, Sizable, StyledExt,
    button::{Button, ButtonVariants},
    input::{Input, InputState},
    searchable_list::SearchableVec,
    select::{Select, SelectState},
};

use crate::appearance::installed_fonts;

use super::Preferences;

const DEFAULT_FONT: &str = "使用默认字体";

pub(super) struct Typography {
    pub(super) interface: Fields,
    pub(super) original: Fields,
    pub(super) translation: Fields,
}

pub(super) struct Fields {
    family: Entity<SelectState<SearchableVec<String>>>,
    pub(super) size: Entity<InputState>,
}

impl Typography {
    pub(super) fn new(config: &Appearance, window: &mut Window, cx: &mut App) -> Self {
        let fonts = installed_fonts(cx);
        Self {
            interface: Fields::new(&config.interface, &fonts, window, cx),
            original: Fields::new(&config.original, &fonts, window, cx),
            translation: Fields::new(&config.translation, &fonts, window, cx),
        }
    }

    fn read(&self, material: Material, cx: &App) -> Result<Appearance, &'static str> {
        Ok(Appearance {
            material,
            interface: self.interface.read(cx)?,
            original: self.original.read(cx)?,
            translation: self.translation.read(cx)?,
        })
    }
}

impl Fields {
    fn new(config: &FontChoice, fonts: &[String], window: &mut Window, cx: &mut App) -> Self {
        let mut choices = vec![DEFAULT_FONT.to_owned()];
        choices.extend_from_slice(fonts);
        let selection = if let Some(family) = &config.family {
            let canonical = crate::appearance::find_font(fonts, family).unwrap_or(family);
            choices
                .iter()
                .position(|font| font == canonical)
                .unwrap_or_else(|| {
                    choices.push(canonical.to_owned());
                    choices.len() - 1
                })
        } else {
            0
        };
        let family = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(choices),
                Some(IndexPath::new(selection)),
                window,
                cx,
            )
            .searchable(true)
        });
        let size = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("默认字号")
                .default_value(config.size.map(|size| size.to_string()).unwrap_or_default())
                .validate(|text, _| {
                    text.is_empty()
                        || text.bytes().all(|byte| byte.is_ascii_digit()) && text.len() <= 2
                })
        });
        Self { family, size }
    }

    fn read(&self, cx: &App) -> Result<FontChoice, &'static str> {
        let family = self
            .family
            .read(cx)
            .selected_value()
            .filter(|family| family.as_str() != DEFAULT_FONT)
            .cloned();
        let size = self.size.read(cx).value();
        let size = if size.is_empty() {
            None
        } else {
            Some(
                size.parse::<u16>()
                    .ok()
                    .filter(|number| (FontChoice::MIN_SIZE..=FontChoice::MAX_SIZE).contains(number))
                    .ok_or("字号须在 10 至 36 之间，留空跟随默认值")?,
            )
        };
        Ok(FontChoice { family, size })
    }

    fn row(&self, title: &'static str) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(div().w(px(95.)).child(title))
            .child(
                div().flex_1().min_w_0().child(
                    Select::new(&self.family)
                        .id(title)
                        .w_full()
                        .small()
                        .accessibility_label(format!("{title}字体"))
                        .menu_max_h(px(260.))
                        .search_placeholder("搜索字体"),
                ),
            )
            .child(
                Input::new(&self.size)
                    .small()
                    .w(px(90.))
                    .aria_label(format!("{title}字号")),
            )
    }
}

impl Preferences {
    pub(super) fn save_typography(&mut self, cx: &mut Context<Self>) {
        match self.typography.read(self.settings.appearance.material, cx) {
            Ok(appearance) => {
                let mut next = self.settings.clone();
                next.appearance = appearance;
                self.apply(next, None, cx);
            }
            Err(error) => self.error(error, cx),
        }
    }

    pub(super) fn appearance_section(&self, cx: &Context<Self>) -> impl IntoElement {
        let preferred = self.settings.appearance.material;
        let muted = cx.theme().muted_foreground;
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_base().font_semibold().child("外观与字体"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(95.)).child("窗口材质"))
                    .children(
                        [(Material::Acrylic, "亚克力"), (Material::Solid, "实色")]
                            .into_iter()
                            .map(|(choice, title)| {
                                Button::new(title)
                                    .small()
                                    .label(title)
                                    .when(preferred == choice, |button| button.primary())
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        let mut next = view.settings.clone();
                                        next.appearance.material = choice;
                                        view.apply(next, None, cx);
                                    }))
                            }),
                    ),
            )
            .when(
                preferred == Material::Acrylic && !self.capabilities.read(cx).acrylic,
                |view| {
                    view.child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child("当前系统或显示设置使用实色"),
                    )
                },
            )
            .child(self.typography.interface.row("软件界面"))
            .child(self.typography.original.row("原文输入"))
            .child(self.typography.translation.row("译文显示"))
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child("字号为 10 至 36。原文和译文默认跟随界面字体。"),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("save-fonts")
                            .small()
                            .primary()
                            .label("保存字体")
                            .on_click(cx.listener(|view, _, _, cx| view.save_typography(cx))),
                    )
                    .child(
                        Button::new("reset-fonts")
                            .small()
                            .label("恢复默认字体")
                            .on_click(cx.listener(|view, _, window, cx| {
                                let mut next = view.settings.clone();
                                next.appearance = Appearance {
                                    material: next.appearance.material,
                                    ..Appearance::default()
                                };
                                if view.apply(next, None, cx) {
                                    view.typography =
                                        Typography::new(&view.settings.appearance, window, cx);
                                    cx.notify();
                                }
                            })),
                    ),
            )
    }
}
