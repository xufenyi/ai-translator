use ai_translator::settings::{FontChoice, Material};
use gpui::{App, Pixels, SharedString, Styled, Window, WindowBackgroundAppearance, px};
use gpui_component::Theme;

pub(crate) fn installed_fonts(cx: &App) -> Vec<String> {
    let mut fonts = cx.text_system().all_font_names();
    fonts.retain(|font| !font.starts_with('.') && !font.trim().is_empty());
    fonts.sort_by_cached_key(|font| font.to_lowercase());
    fonts.dedup_by(|left, right| left.eq_ignore_ascii_case(right));
    fonts
}

pub(crate) fn find_font<'a>(fonts: &'a [String], family: &str) -> Option<&'a str> {
    let lowercase = family.to_lowercase();
    fonts
        .iter()
        .find(|font| font.eq_ignore_ascii_case(family) || font.to_lowercase() == lowercase)
        .map(String::as_str)
}

#[derive(Clone, Default)]
pub(crate) struct Font {
    pub(crate) family: Option<SharedString>,
    pub(crate) size: Option<Pixels>,
}

impl Font {
    pub(crate) fn resolve(choice: &FontChoice, fonts: &[String]) -> Self {
        Self {
            family: choice
                .family
                .as_deref()
                .and_then(|family| find_font(fonts, family))
                .map(|family| SharedString::from(family.to_owned())),
            size: choice.size.map(|size| px(f32::from(size))),
        }
    }

    pub(crate) fn style<T: Styled>(&self, mut view: T) -> T {
        if let Some(family) = &self.family {
            view = view.font_family(family.clone());
        }
        if let Some(size) = self.size {
            view = view.text_size(size);
        }
        view
    }

    pub(crate) fn apply_interface(&self, cx: &mut App) {
        let family = self
            .family
            .clone()
            .unwrap_or_else(|| ".SystemUIFont".into());
        let size = self.size.unwrap_or(px(16.));
        Theme::update(cx, |theme| {
            theme.font_family = family;
            theme.font_size = size;
        });
    }
}

pub(crate) fn material(window: &Window, choice: Material, supported: bool) -> bool {
    let acrylic = choice == Material::Acrylic && supported;
    window.set_background_appearance(if acrylic {
        WindowBackgroundAppearance::Blurred
    } else {
        WindowBackgroundAppearance::Opaque
    });
    acrylic
}
