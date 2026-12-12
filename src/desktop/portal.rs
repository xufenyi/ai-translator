use std::time::Duration;

use ashpd::desktop::{
    CreateSessionOptions, Session,
    global_shortcuts::{BindShortcutsOptions, GlobalShortcuts, NewShortcut},
};
use async_channel::Sender;
use futures_util::StreamExt;
use gpui::{Keystroke, OperatingSystem};
use tokio::{runtime::Runtime, sync::watch, time::timeout};

use super::Command;

const ID: &str = "show-window";
const CALL_TIMEOUT: Duration = Duration::from_secs(5);
const CONSENT_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Clone)]
struct Registration {
    generation: u64,
    trigger: String,
}

pub(super) struct Handle {
    requests: watch::Sender<Option<Registration>>,
    generation: u64,
    active: bool,
}

impl Handle {
    pub(super) fn new(runtime: &Runtime, commands: Sender<Command>) -> Self {
        let (requests, receiver) = watch::channel(None);
        runtime.spawn(run(receiver, commands));
        Self {
            requests,
            generation: 0,
            active: false,
        }
    }

    pub(super) fn change(&mut self, shortcut: Option<&str>, os: OperatingSystem) -> String {
        self.generation += 1;
        self.active = false;
        let registration = shortcut
            .and_then(|key| trigger(key, os))
            .map(|trigger| Registration {
                generation: self.generation,
                trigger,
            });
        let pending = registration.is_some();
        if self.requests.send(registration).is_err() {
            return "桌面 Portal 连接已关闭".into();
        }
        if pending {
            "等待桌面 Portal 授权".into()
        } else if shortcut.is_some() {
            "桌面 Portal 无法使用此快捷键".into()
        } else {
            "无".into()
        }
    }

    pub(super) fn status(&mut self, generation: u64, active: bool) -> bool {
        if generation != self.generation {
            return false;
        }
        self.active = active;
        true
    }

    pub(super) fn active(&self) -> bool {
        self.active
    }

    pub(super) fn matches(&self, generation: u64) -> bool {
        self.active && generation == self.generation
    }
}

async fn run(mut updates: watch::Receiver<Option<Registration>>, commands: Sender<Command>) {
    loop {
        let request = updates.borrow_and_update().clone();
        if let Some(request) = request {
            let generation = request.generation;
            let new = tokio::select! {
                biased;
                changed = updates.changed() => {
                    if changed.is_err() { return; }
                    continue;
                }
                result = timeout(CALL_TIMEOUT, connect()) => result,
            };
            match new {
                Ok(Ok((portal, session))) => {
                    let changed = tokio::select! {
                        biased;
                        changed = updates.changed() => Some(changed),
                        _ = listen(&portal, &session, request, &commands) => None,
                    };
                    let _ = timeout(CALL_TIMEOUT, session.close()).await;
                    if let Some(changed) = changed {
                        if changed.is_err() {
                            return;
                        }
                        continue;
                    }
                }
                _ => publish(
                    &commands,
                    generation,
                    "当前桌面未提供可用的全局快捷键 Portal",
                    false,
                ),
            }
        }
        if updates.changed().await.is_err() {
            return;
        }
    }
}

async fn connect() -> Result<(GlobalShortcuts, Session<GlobalShortcuts>), ashpd::Error> {
    let portal = GlobalShortcuts::new().await?;
    let session = portal
        .create_session(CreateSessionOptions::default())
        .await?;
    Ok((portal, session))
}

async fn listen(
    portal: &GlobalShortcuts,
    session: &Session<GlobalShortcuts>,
    request: Registration,
    commands: &Sender<Command>,
) {
    let generation = request.generation;
    let Ok(path) = serde_json::to_value(session) else {
        publish(commands, generation, "无法读取 Portal 会话", false);
        return;
    };
    let Ok(Ok((activated, changed, closed))) = timeout(CALL_TIMEOUT, async {
        Ok::<_, ashpd::Error>((
            portal.receive_activated().await?,
            portal.receive_shortcuts_changed().await?,
            session.receive_closed().await?,
        ))
    })
    .await
    else {
        publish(commands, generation, "无法监听桌面 Portal 快捷键", false);
        return;
    };
    let binding =
        [NewShortcut::new(ID, "显示 AI 翻译器").preferred_trigger(request.trigger.as_str())];
    let reply = timeout(
        CONSENT_TIMEOUT,
        portal.bind_shortcuts(session, &binding, None, BindShortcutsOptions::default()),
    )
    .await;
    let mut active = match reply {
        Ok(Ok(response)) => match response.response() {
            Ok(response) => report_shortcut(commands, generation, response.shortcuts()),
            Err(_) => {
                publish(commands, generation, "桌面未授权或拒绝了快捷键", false);
                return;
            }
        },
        Ok(Err(_)) => {
            publish(commands, generation, "桌面未授权或拒绝了快捷键", false);
            return;
        }
        Err(_) => {
            publish(commands, generation, "等待桌面授权超时，可重试注册", false);
            return;
        }
    };
    tokio::pin!(activated, changed, closed);
    loop {
        tokio::select! {
            _ = closed.next() => break,
            event = activated.next() => match event {
                Some(event) if active && event.shortcut_id() == ID
                    && path.as_str() == Some(event.session_handle().as_str()) => {
                    let _ = commands.try_send(Command::PortalShow(generation));
                }
                Some(_) => {}
                None => break,
            },
            event = changed.next() => match event {
                Some(event) if path.as_str() == Some(event.session_handle().as_str()) => {
                    active = report_shortcut(commands, generation, event.shortcuts());
                }
                Some(_) => {}
                None => break,
            },
        }
    }
    publish(commands, generation, "桌面已关闭快捷键授权会话", false);
}

fn report_shortcut(
    commands: &Sender<Command>,
    generation: u64,
    shortcuts: &[ashpd::desktop::global_shortcuts::Shortcut],
) -> bool {
    if let Some(shortcut) = shortcuts
        .iter()
        .find(|item| item.id() == ID && !item.trigger_description().is_empty())
    {
        publish(
            commands,
            generation,
            format!("桌面已绑定 · {}", shortcut.trigger_description()),
            true,
        );
        true
    } else {
        publish(
            commands,
            generation,
            "桌面未分配触发组合，可重试注册",
            false,
        );
        false
    }
}

fn publish(commands: &Sender<Command>, generation: u64, status: impl Into<String>, active: bool) {
    let _ = commands.try_send(Command::PortalStatus {
        generation,
        status: status.into(),
        active,
    });
}

fn trigger(value: &str, os: OperatingSystem) -> Option<String> {
    let key = Keystroke::parse_with_os(value, os).ok()?;
    let mods = key.modifiers;
    let mut parts = Vec::new();
    for (enabled, name) in [
        (mods.control, "CTRL"),
        (mods.alt, "ALT"),
        (mods.shift, "SHIFT"),
        (mods.platform, "LOGO"),
    ] {
        if enabled {
            parts.push(name);
        }
    }
    let function;
    let symbol = match key.key.as_str() {
        "enter" => "Return",
        "escape" => "Escape",
        "backspace" => "BackSpace",
        "," => "comma",
        "." => "period",
        "-" => "minus",
        "=" => "equal",
        "+" => "plus",
        key if key
            .strip_prefix('f')
            .is_some_and(|suffix| suffix.parse::<u8>().is_ok()) =>
        {
            function = key.to_ascii_uppercase();
            &function
        }
        key => key,
    };
    parts.push(symbol);
    Some(parts.join("+"))
}
