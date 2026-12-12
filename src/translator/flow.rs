use std::time::{Duration, Instant};

use ai_translator::{
    diagnostics::Event,
    settings::Settings,
    translation::{Finish, IncompleteReason, TranslationError, TranslationRequest},
};
use gpui::{Context, Window};

use crate::workflow::Snapshot;

use super::{MenuKind, Tone, TranslatorWindow};

enum Response {
    Delta(String),
    Finish(Result<Finish, TranslationError>),
}

impl TranslatorWindow {
    pub(super) fn check_availability(&mut self) {
        self.unavailable = match (self.settings.selected_model(), &self.secrets, &self.client) {
            (None, _, _) => Some("请先在设置中添加服务商和模型".into()),
            (_, None, _) => Some("无法打开 API Key 存储目录".into()),
            (_, _, None) => Some("无法初始化翻译连接".into()),
            (Some((provider, _)), Some(secrets), Some(_)) => match secrets.get(&provider.id) {
                Ok(Some(_)) => None,
                Ok(None) => Some(format!("请为 {} 配置 API Key", provider.name)),
                Err(error) => Some(error.to_string()),
            },
        };
    }

    pub(super) fn cancel_countdown(&mut self) {
        self.workflow.cancel_countdown();
        self.timer_task.take();
    }

    pub(super) fn sync_input(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let value = self.source.read(cx).value();
        let snapshot = Snapshot::new(&value, &self.settings);
        let was_active = self.workflow.active_id().is_some();
        if !self.workflow.change(snapshot) {
            return false;
        }
        self.cancel_countdown();
        if was_active {
            self.response_task.take();
            self.show_finished_text(window, cx);
            self.log(Event::TranslationStopped);
        }
        self.notice = None;
        self.suggestion = None;
        true
    }

    pub(super) fn input_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.source.read(cx).is_composing() && self.sync_input(window, cx) {
            self.arm_countdown(window, cx);
        }
        cx.notify();
    }

    fn auto_allowed(&self, window: &Window, cx: &Context<Self>) -> bool {
        self.settings.general.auto_submit
            && self.unavailable.is_none()
            && self.open_menu.is_none()
            && !self.source.read(cx).is_composing()
            && !self.hidden
            && window.is_window_active()
            && window.is_visible()
    }

    fn arm_countdown(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.auto_allowed(window, cx) {
            return;
        }
        let general = &self.settings.general;
        let Some(countdown) = self.workflow.arm(
            Instant::now(),
            Duration::from_secs(general.idle_seconds.into()),
            Duration::from_secs(general.countdown_seconds.into()),
        ) else {
            return;
        };
        self.timer_task = Some(cx.spawn_in(window, async move |entity, cx| {
            let mut next = countdown.starts;
            loop {
                cx.background_executor()
                    .timer(next.saturating_duration_since(Instant::now()))
                    .await;
                let result = cx.update(|window, cx| {
                    entity.update(cx, |this, cx| {
                        if this.workflow.countdown.map(|timer| timer.id) != Some(countdown.id) {
                            return false;
                        }
                        if !this.auto_allowed(window, cx) {
                            this.cancel_countdown();
                            cx.notify();
                            return false;
                        }
                        if this.workflow.due(countdown.id, Instant::now()) {
                            this.submit(Some(countdown.id), window, cx);
                            return false;
                        }
                        cx.notify();
                        true
                    })
                });
                if !matches!(result, Ok(Ok(true))) {
                    break;
                }
                next = (Instant::now() + Duration::from_millis(40)).min(countdown.ends);
            }
        }));
    }

    pub(super) fn submit(
        &mut self,
        automatic: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let measured_at = self.timings.enabled.then(Instant::now);
        if self.source.read(cx).is_composing() || self.open_menu.is_some() {
            return;
        }
        // A queued input notification must never let a timer submit a newer draft.
        let changed = self.sync_input(window, cx);
        if let Some(id) = automatic
            && (changed || !self.workflow.due(id, Instant::now()) || !self.auto_allowed(window, cx))
        {
            if changed {
                self.arm_countdown(window, cx);
                cx.notify();
            }
            return;
        }
        if self.unavailable.is_some() {
            return;
        }
        let Some((id, cancellation)) = self.workflow.start() else {
            return;
        };
        self.timings.translation_requested = measured_at;
        self.timings.received_text = false;
        self.cancel_countdown();
        let source = self.source.read(cx).value();
        let Some((runtime, client)) = &self.client else {
            self.receive_finish(id, Err(TranslationError::Client), window, cx);
            return;
        };
        let request = self
            .secrets
            .as_ref()
            .ok_or(TranslationError::MissingApiKey)
            .and_then(|secrets| {
                TranslationRequest::from_settings(&self.settings, secrets, &source)
            });
        let request = match request {
            Ok(request) => request,
            Err(error) => {
                self.check_availability();
                self.receive_finish(id, Err(error), window, cx);
                return;
            }
        };
        self.notice = None;
        let client = client.clone();
        let (sender, receiver) = async_channel::unbounded();
        runtime.spawn(async move {
            let outcome = client
                .translate(&request, &cancellation, |text| {
                    let _ = sender.try_send(Response::Delta(text.into()));
                })
                .await;
            let _ = sender.try_send(Response::Finish(outcome));
        });
        self.log(Event::TranslationStarted);
        self.response_task = Some(cx.spawn_in(window, async move |entity, cx| {
            while let Ok(response) = receiver.recv().await {
                let changed = cx.update(|window, cx| {
                    entity.update(cx, |this, cx| match response {
                        Response::Delta(text) => {
                            if this.workflow.append(id, &text) {
                                this.timings.received_text = true;
                                cx.notify();
                            }
                            true
                        }
                        Response::Finish(outcome) => {
                            this.receive_finish(id, outcome, window, cx);
                            false
                        }
                    })
                });
                if !matches!(changed, Ok(Ok(true))) {
                    return;
                }
            }
            let _ = cx.update(|window, cx| {
                entity.update(cx, |this, cx| {
                    this.receive_finish(id, Err(TranslationError::Network), window, cx);
                })
            });
        }));
        cx.notify();
    }

    fn receive_finish(
        &mut self,
        id: u64,
        outcome: Result<Finish, TranslationError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .workflow
            .finish(id, matches!(outcome, Ok(Finish::Completed)))
        {
            return;
        }
        self.show_finished_text(window, cx);
        self.log(Event::for_outcome(&outcome));
        self.tone = match &outcome {
            Ok(Finish::Incomplete(_)) => Tone::Warning,
            Err(_) => Tone::Error,
            _ => Tone::Info,
        };
        self.notice = match outcome {
            Ok(Finish::Completed) => None,
            Ok(Finish::Cancelled) => Some("已停止翻译".into()),
            Ok(Finish::Incomplete(reason)) => Some(
                match reason {
                    IncompleteReason::OutputLimit => "译文未完成，已达到模型输出上限",
                    IncompleteReason::ContentFiltered => "译文未完成，服务商限制了输出",
                    IncompleteReason::EndWithoutCompletion => "译文未完成，连接提前结束",
                    IncompleteReason::Other => "服务商返回了未完成的译文",
                }
                .into(),
            ),
            Err(error) => Some(error.to_string()),
        };
        cx.notify();
    }

    pub(super) fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workflow.stop() {
            self.response_task.take();
            self.show_finished_text(window, cx);
            self.report(Tone::Info, "已停止翻译");
            self.log(Event::TranslationStopped);
            cx.notify();
        }
    }

    pub(super) fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.source.read(cx).value().trim().is_empty() {
            return;
        }
        self.cancel_countdown();
        self.workflow.clear();
        self.response_task.take();
        self.show_finished_text(window, cx);
        self.source.update(cx, |source, cx| {
            source.set_value("", window, cx);
            source.focus(window, cx);
        });
        self.notice = None;
        self.suggestion = None;
        cx.notify();
    }

    fn show_finished_text(&self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.workflow.result();
        if self.output.read(cx).value().as_ref() != text {
            self.output
                .update(cx, |output, cx| output.set_value(text, window, cx));
        }
    }

    pub(super) fn toggle_automatic(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_countdown();
        let enabled = !self.settings.general.auto_submit;
        self.settings.general.auto_submit = enabled;
        self.persist(|settings| settings.general.auto_submit = enabled);
        if enabled {
            self.sync_input(window, cx);
            self.arm_countdown(window, cx);
        }
        cx.notify();
    }

    pub(super) fn menu_opened(&mut self, kind: MenuKind, open: bool, cx: &mut Context<Self>) {
        if open {
            self.open_menu = Some(kind);
            self.cancel_countdown();
        } else if self.open_menu == Some(kind) {
            self.open_menu = None;
        }
        cx.notify();
    }

    pub(super) fn select(
        &mut self,
        kind: MenuKind,
        provider: Option<String>,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous = self.settings.selection.clone();
        self.open_menu = None;
        let change = |settings: &mut Settings| match kind {
            MenuKind::Target => settings.selection.target_language.clone_from(&value),
            MenuKind::Addition => settings.selection.addition.clone_from(&value),
            MenuKind::Model => {
                settings.selection.provider.clone_from(&provider);
                settings.selection.model = Some(value.clone());
            }
        };
        change(&mut self.settings);
        if previous != self.settings.selection {
            self.check_availability();
            self.persist(change);
            self.input_changed(window, cx);
        }
    }

    fn persist(&mut self, change: impl FnOnce(&mut Settings)) {
        self.config_notice = self
            .store
            .as_ref()
            .and_then(|store| store.update(change).err())
            .map(|error| error.to_string());
    }
}
