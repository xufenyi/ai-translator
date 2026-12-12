mod window;

use async_channel::Sender;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem},
};

pub(crate) use window::{clipboard_version, hide, set_top, show, start_drag, supports_top};

pub(crate) const SUPPORTS_CLIPBOARD_VERSION: bool =
    cfg!(any(target_os = "windows", target_os = "macos"));

#[derive(Clone, Copy)]
pub(crate) enum Command {
    Show,
    ToggleTop,
    Quit,
}

pub(crate) struct Desktop {
    tray: Option<TrayIcon>,
    tray_pin: CheckMenuItem,
    tray_status: String,
    manager: Option<GlobalHotKeyManager>,
    hotkey: Option<HotKey>,
    registered: bool,
    hotkey_status: String,
    backend: &'static str,
}

impl Desktop {
    pub(crate) fn new(
        window: &Window,
        commands: Sender<Command>,
        smoke_test: bool,
        shortcut: Option<&str>,
    ) -> Self {
        let backend = match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Win32(_)) => "Windows",
            Ok(RawWindowHandle::AppKit(_)) => "macOS",
            Ok(RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)) => "Linux · X11",
            Ok(RawWindowHandle::Wayland(_)) => "Linux · Wayland",
            _ => "未知窗口后端",
        };
        let hotkey =
            shortcut.and_then(|shortcut| shortcut.replace('-', "+").parse::<HotKey>().ok());
        let tray_pin = CheckMenuItem::new("窗口置顶", supports_top(window), false, None);

        let (tray, tray_status) = if smoke_test {
            (None, "冒烟测试".into())
        } else {
            match build_tray(&tray_pin, commands.clone()) {
                Ok(tray) => {
                    let status = if cfg!(target_os = "linux") {
                        "已提交给系统，面板可见性待查"
                    } else {
                        "已注册"
                    };
                    (Some(tray), status.into())
                }
                Err(error) => (None, format!("不可用（{error}）")),
            }
        };
        let (manager, hotkey_status) = if smoke_test {
            (None, "冒烟测试".into())
        } else if backend == "Linux · Wayland" {
            (None, "需桌面 Portal，使用托盘或任务切换".into())
        } else if let Some(hotkey) = hotkey {
            match GlobalHotKeyManager::new() {
                Ok(manager) => {
                    let id = hotkey.id();
                    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
                        if event.id == id && event.state == HotKeyState::Pressed {
                            let _ = commands.try_send(Command::Show);
                        }
                    }));
                    (Some(manager), "无".into())
                }
                Err(error) => (None, format!("不可用（{error}）")),
            }
        } else {
            (
                None,
                if shortcut.is_some() {
                    "格式无效"
                } else {
                    "无"
                }
                .into(),
            )
        };
        let mut desktop = Self {
            tray,
            tray_pin,
            tray_status,
            manager,
            hotkey,
            registered: false,
            hotkey_status,
            backend,
        };
        desktop.set_hotkey(true);
        desktop
    }

    pub(crate) fn set_hotkey(&mut self, enable: bool) {
        let (Some(manager), Some(hotkey)) = (&self.manager, self.hotkey) else {
            return;
        };
        if enable == self.registered {
            return;
        }
        let result = if enable {
            manager.register(hotkey)
        } else {
            manager.unregister(hotkey)
        };
        match result {
            Ok(()) => {
                self.registered = enable;
                self.hotkey_status = if enable {
                    hotkey.to_string()
                } else {
                    "无".into()
                };
            }
            Err(error) => {
                let action = if enable {
                    "无法注册"
                } else {
                    "无法注销"
                };
                self.hotkey_status = format!("{action}（{error}）");
            }
        }
    }

    pub(crate) fn hotkey_enabled(&self) -> bool {
        self.registered
    }

    pub(crate) fn can_register(&self) -> bool {
        self.manager.is_some()
    }

    pub(crate) fn has_tray(&self) -> bool {
        self.tray.is_some()
    }

    pub(crate) fn has_restore_shortcut(&self) -> bool {
        self.registered || (self.tray.is_some() && !cfg!(target_os = "linux"))
    }

    pub(crate) fn set_pinned(&self, pinned: bool) {
        self.tray_pin.set_checked(pinned);
    }

    pub(crate) fn status(&self) -> String {
        format!(
            "{}  ·  托盘 {}  ·  呼出键 {}",
            self.backend, self.tray_status, self.hotkey_status
        )
    }
}

fn build_tray(
    pin: &CheckMenuItem,
    commands: Sender<Command>,
) -> Result<TrayIcon, Box<dyn std::error::Error>> {
    let menu = Menu::new();
    let show = MenuItem::new("显示主窗口", true, None);
    let quit = MenuItem::new("退出", true, None);
    menu.append_items(&[&show, pin, &quit])?;
    let show_id = show.id().clone();
    let pin_id = pin.id().clone();
    let quit_id = quit.id().clone();
    let menu_commands = commands.clone();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        let command = if event.id == show_id {
            Command::Show
        } else if event.id == pin_id {
            Command::ToggleTop
        } else if event.id == quit_id {
            Command::Quit
        } else {
            return;
        };
        let _ = menu_commands.try_send(command);
    }));
    TrayIconEvent::set_event_handler(Some(move |event| {
        if matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        ) {
            let _ = commands.try_send(Command::Show);
        }
    }));
    let builder = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip("AI 翻译器");
    let icon = probe_icon()?;
    #[cfg(target_os = "macos")]
    let builder = builder.with_icon_templated(icon);
    #[cfg(not(target_os = "macos"))]
    let builder = builder.with_icon(icon);
    Ok(builder.build()?)
}

fn probe_icon() -> Result<Icon, tray_icon::BadIcon> {
    let mut rgba = Vec::with_capacity(24 * 24 * 4);
    for y in 0..24 {
        for x in 0..24 {
            let dot = (17..21).contains(&x) && (15..19).contains(&y);
            let mark = ((4..19).contains(&x) && (5..8).contains(&y))
                || ((10..13).contains(&x) && (5..19).contains(&y));
            let color = if dot || mark {
                [17, 128, 104, 255]
            } else {
                [0, 0, 0, 0]
            };
            rgba.extend_from_slice(&color);
        }
    }
    Icon::from_rgba(rgba, 24, 24)
}
