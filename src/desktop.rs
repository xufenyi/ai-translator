mod clipboard;
mod placement;
#[cfg(target_os = "linux")]
mod portal;
mod window;

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use async_channel::Sender;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use gpui::{OperatingSystem, Window, WindowOptions};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem},
};

pub(crate) use placement::{initial_bounds, recover_window_position};
#[cfg(target_os = "macos")]
pub(crate) use window::TitlebarDrag;
#[cfg(target_os = "windows")]
pub(crate) use window::set_window_icon;
pub(crate) use window::{hide, set_top, show, supports_acrylic, supports_top};

pub(crate) fn window_options() -> WindowOptions {
    WindowOptions {
        app_id: Some("io.aitranslator.desktop".into()),
        #[cfg(target_os = "linux")]
        icon: {
            static ICON: std::sync::OnceLock<Option<Arc<image::RgbaImage>>> =
                std::sync::OnceLock::new();
            ICON.get_or_init(|| load_app_icon(128).ok().map(Arc::new))
                .clone()
        },
        ..Default::default()
    }
}

#[derive(Clone)]
pub(crate) enum Command {
    Show,
    Settings,
    ToggleTop,
    RetryHotkey,
    ReloadSettings,
    #[cfg(target_os = "linux")]
    PortalStatus {
        generation: u64,
        status: String,
        active: bool,
    },
    #[cfg(target_os = "linux")]
    PortalShow(u64),
    Quit,
}

#[derive(Clone)]
pub(crate) struct Capabilities {
    pub(crate) hotkey: String,
    pub(crate) tray: String,
    pub(crate) pin: bool,
    pub(crate) clipboard: bool,
    pub(crate) acrylic: bool,
}

pub(crate) struct Desktop {
    tray: Option<TrayIcon>,
    tray_pin: CheckMenuItem,
    tray_status: String,
    manager: Option<GlobalHotKeyManager>,
    registered: Option<HotKey>,
    route: Arc<AtomicU64>,
    hotkey_status: String,
    backend: &'static str,
    commands: Sender<Command>,
    smoke_test: bool,
    pin_supported: bool,
    acrylic_supported: bool,
    clipboard: clipboard::Monitor,
    #[cfg(target_os = "linux")]
    portal: Option<portal::Handle>,
}

impl Desktop {
    pub(crate) fn new(window: &Window, commands: Sender<Command>, smoke_test: bool) -> Self {
        let backend = match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Win32(_)) => "Windows",
            Ok(RawWindowHandle::AppKit(_)) => "macOS",
            Ok(RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)) => "Linux · X11",
            Ok(RawWindowHandle::Wayland(_)) => "Linux · Wayland",
            _ => "未知窗口后端",
        };
        let pin_supported = supports_top(window);
        let tray_pin = CheckMenuItem::new("窗口置顶", pin_supported, false, None);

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
        Self {
            tray,
            tray_pin,
            tray_status,
            manager: None,
            registered: None,
            route: Arc::new(AtomicU64::new(0)),
            hotkey_status: "无".into(),
            backend,
            commands,
            smoke_test,
            pin_supported,
            acrylic_supported: supports_acrylic(window),
            clipboard: clipboard::Monitor::new(backend),
            #[cfg(target_os = "linux")]
            portal: None,
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn start_portal(&mut self, runtime: &tokio::runtime::Runtime) {
        if self.backend == "Linux · Wayland" && !self.smoke_test {
            self.portal = Some(portal::Handle::new(runtime, self.commands.clone()));
        }
    }

    pub(crate) fn set_shortcut(&mut self, shortcut: Option<&str>, os: OperatingSystem) {
        self.route.store(0, Ordering::Release);
        if let (Some(manager), Some(previous)) = (&self.manager, self.registered) {
            if let Err(error) = manager.unregister(previous) {
                self.hotkey_status = format!("注销失败，已停止响应（{error}）");
                return;
            }
            self.registered = None;
        }
        #[cfg(target_os = "linux")]
        if let Some(portal) = &mut self.portal {
            self.hotkey_status = portal.change(shortcut, os);
            return;
        }
        let Some(shortcut) = shortcut else {
            self.hotkey_status = "无".into();
            return;
        };
        if self.smoke_test {
            self.hotkey_status = "冒烟测试".into();
            return;
        }
        if self.backend == "Linux · Wayland" {
            self.hotkey_status = "需桌面 Portal，使用托盘或任务切换".into();
            return;
        }
        let Some(hotkey) = crate::shortcuts::native(shortcut, os) else {
            self.hotkey_status = "系统无法识别此快捷键".into();
            return;
        };
        if self.manager.is_none() {
            match GlobalHotKeyManager::new() {
                Ok(manager) => {
                    let route = self.route.clone();
                    let commands = self.commands.clone();
                    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
                        if route.load(Ordering::Acquire) == u64::from(event.id) + 1
                            && event.state == HotKeyState::Pressed
                        {
                            let _ = commands.try_send(Command::Show);
                        }
                    }));
                    self.manager = Some(manager);
                }
                Err(error) => {
                    self.hotkey_status = format!("系统热键不可用（{error}）");
                    return;
                }
            }
        }
        match self
            .manager
            .as_ref()
            .expect("hotkey manager")
            .register(hotkey)
        {
            Ok(()) => {
                self.registered = Some(hotkey);
                self.route
                    .store(u64::from(hotkey.id()) + 1, Ordering::Release);
                self.hotkey_status = format!("已注册 · {hotkey}");
            }
            Err(error) => {
                self.hotkey_status = format!("注册失败，可能冲突或需要系统授权（{error}）");
            }
        }
    }

    pub(crate) fn hotkey_enabled(&self) -> bool {
        #[cfg(target_os = "linux")]
        if let Some(portal) = &self.portal {
            return portal.active();
        }
        self.route.load(Ordering::Acquire) != 0
    }

    pub(crate) fn can_register(&self) -> bool {
        self.manager.is_some()
    }

    pub(crate) fn has_tray(&self) -> bool {
        self.tray.is_some()
    }

    pub(crate) fn has_restore_shortcut(&self) -> bool {
        self.hotkey_enabled() || (self.tray.is_some() && !cfg!(target_os = "linux"))
    }

    pub(crate) fn capabilities(&self) -> Capabilities {
        Capabilities {
            hotkey: self.hotkey_status.clone(),
            tray: format!("{} · {}", self.backend, self.tray_status),
            pin: self.pin_supported,
            clipboard: self.clipboard.supported(),
            acrylic: self.acrylic_supported,
        }
    }

    pub(crate) fn refresh_material(&mut self, window: &Window) {
        self.acrylic_supported = supports_acrylic(window);
    }

    pub(crate) fn report_invalid_shortcut(&mut self) {
        self.hotkey_status = "快捷键无效或与应用内快捷键重复".into();
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn portal_status(&mut self, generation: u64, status: String, active: bool) {
        if let Some(portal) = &mut self.portal
            && portal.status(generation, active)
        {
            self.hotkey_status = status;
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn portal_activated(&self, generation: u64) -> bool {
        self.portal
            .as_ref()
            .is_some_and(|portal| portal.matches(generation))
    }

    pub(crate) fn clipboard_version(&mut self) -> Option<u64> {
        self.clipboard.version()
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

    #[cfg(target_os = "windows")]
    pub(crate) fn verify_conflict(&mut self, os: OperatingSystem) {
        let shortcut = "ctrl-alt-shift-f11";
        let occupied = crate::shortcuts::native(shortcut, os).expect("valid conflict test key");
        let other = GlobalHotKeyManager::new().expect("create competing hotkey window");
        other
            .register(occupied)
            .expect("temporarily occupy test shortcut");
        self.set_shortcut(Some(shortcut), os);
        let disabled = !self.hotkey_enabled();
        let status = self.hotkey_status.clone();
        other.unregister(occupied).expect("release test shortcut");
        assert!(disabled && status.contains("注册失败"), "{status}");
        self.set_shortcut(Some(shortcut), os);
        assert!(self.hotkey_enabled(), "{}", self.hotkey_status);
        self.set_shortcut(None, os);
        assert!(!self.hotkey_enabled());
        assert_eq!(self.hotkey_status, "无");
    }
}

fn build_tray(
    pin: &CheckMenuItem,
    commands: Sender<Command>,
) -> Result<TrayIcon, Box<dyn std::error::Error>> {
    let menu = Menu::new();
    let show = MenuItem::new("显示主窗口", true, None);
    let settings = MenuItem::new("设置", true, None);
    let quit = MenuItem::new("退出", true, None);
    menu.append_items(&[&show, &settings, pin, &quit])?;
    let show_id = show.id().clone();
    let settings_id = settings.id().clone();
    let pin_id = pin.id().clone();
    let quit_id = quit.id().clone();
    let menu_commands = commands.clone();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        let command = if event.id == show_id {
            Command::Show
        } else if event.id == settings_id {
            Command::Settings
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
    let builder = builder.with_icon(app_icon()?);
    Ok(builder.build()?)
}

fn app_icon() -> Result<Icon, Box<dyn std::error::Error>> {
    let image = load_app_icon(32)?;
    let (width, height) = image.dimensions();
    Ok(Icon::from_rgba(image.into_raw(), width, height)?)
}

fn load_app_icon(size: u32) -> image::ImageResult<image::RgbaImage> {
    let source = image::load_from_memory_with_format(
        include_bytes!("../assets/icon.png"),
        image::ImageFormat::Png,
    )?;
    Ok(source
        .resize(size, size, image::imageops::FilterType::Lanczos3)
        .into_rgba8())
}
