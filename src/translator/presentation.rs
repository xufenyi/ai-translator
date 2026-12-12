use std::time::Instant;

use gpui::{Context, Focusable, Window};

use crate::{
    appearance::{self, Font},
    desktop,
};

use super::TranslatorWindow;

#[derive(Default)]
pub(super) struct Presentation {
    pub(super) acrylic: bool,
    pub(super) original_font: Font,
    pub(super) translation_font: Font,
    interface_font: Font,
}

#[derive(Default)]
pub(super) struct Timings {
    pub(super) enabled: bool,
    pub(super) show_requested: Option<Instant>,
    pub(super) translation_requested: Option<Instant>,
    pub(super) received_text: bool,
}

impl TranslatorWindow {
    pub(super) fn refresh_fonts(&mut self, cx: &mut Context<Self>) {
        let settings = &self.settings.appearance;
        let fonts = if [
            &settings.interface,
            &settings.original,
            &settings.translation,
        ]
        .iter()
        .any(|choice| choice.family.is_some())
        {
            appearance::installed_fonts(cx)
        } else {
            Vec::new()
        };
        self.presentation.interface_font = Font::resolve(&settings.interface, &fonts);
        self.presentation.original_font = Font::resolve(&settings.original, &fonts);
        self.presentation.translation_font = Font::resolve(&settings.translation, &fonts);
        self.presentation.interface_font.apply_interface(cx);
        cx.notify();
    }

    pub(super) fn refresh_material(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.desktop.refresh_material(window);
        let acrylic = self.desktop.capabilities().acrylic;
        self.presentation.acrylic =
            appearance::material(window, self.settings.appearance.material, acrylic);
        self.update_capabilities(cx);
        cx.notify();
    }

    pub(super) fn show_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.timings.enabled {
            self.timings.show_requested = Some(Instant::now());
        }
        self.hidden = false;
        self.refresh_material(window, cx);
        cx.activate(true);
        desktop::show(window);
        desktop::recover_window_position(window, cx);
        self.source.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    pub(super) fn measure_render(&mut self, window: &Window, cx: &Context<Self>) {
        if window.is_window_active()
            && window.is_visible()
            && self.source.focus_handle(cx).is_focused(window)
            && let Some(start) = self.timings.show_requested.take()
        {
            println!(
                "recall-to-input-ready {:.2} ms",
                start.elapsed().as_secs_f64() * 1000.
            );
        }
        if window.is_visible()
            && self.timings.received_text
            && let Some(start) = self.timings.translation_requested.take()
        {
            println!(
                "submit-to-first-text-render {:.2} ms",
                start.elapsed().as_secs_f64() * 1000.
            );
        }
    }
}
