use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub(crate) fn supports_acrylic(window: &Window) -> bool {
    #[cfg(target_os = "windows")]
    {
        win32_handle(window).is_ok() && windows_allows_translucency()
    }
    #[cfg(target_os = "macos")]
    {
        appkit_window(window).is_ok()
            && !objc2_app_kit::NSWorkspace::sharedWorkspace()
                .accessibilityDisplayShouldReduceTransparency()
    }
    #[cfg(target_os = "linux")]
    {
        let _ = window;
        false
    }
}

#[cfg(target_os = "windows")]
fn windows_allows_translucency() -> bool {
    use windows::{
        Win32::{
            Foundation::ERROR_SUCCESS,
            Graphics::Dwm::DwmIsCompositionEnabled,
            System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
            UI::{
                Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
                WindowsAndMessaging::{
                    SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
                },
            },
        },
        core::w,
    };
    let mut contrast = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let mut transparency: u32 = 1;
    let mut bytes = size_of::<u32>() as u32;
    // The system calls write only to correctly sized local values.
    unsafe {
        if !DwmIsCompositionEnabled().is_ok_and(|value| value.as_bool()) {
            return false;
        }
        if SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            Some((&mut contrast as *mut HIGHCONTRASTW).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS::default(),
        )
        .is_ok()
            && contrast.dwFlags.contains(HCF_HIGHCONTRASTON)
        {
            return false;
        }
        let result = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut transparency as *mut u32).cast()),
            Some(&mut bytes),
        );
        result != ERROR_SUCCESS || transparency != 0
    }
}

pub(crate) fn supports_top(window: &Window) -> bool {
    !matches!(
        HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()),
        Err(_) | Ok(RawWindowHandle::Wayland(_))
    )
}

pub(crate) fn hide(window: &Window, has_restore_shortcut: bool) {
    #[cfg(target_os = "windows")]
    if has_restore_shortcut && let Ok(hwnd) = win32_handle(window) {
        // The raw handle is used on the GPUI thread while its window is alive.
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::SW_HIDE,
            );
        }
        return;
    }

    #[cfg(target_os = "macos")]
    if has_restore_shortcut && let Ok(native) = appkit_window(window) {
        // NSView owns the window relationship; the call stays on the main thread.
        unsafe {
            let _: () =
                objc2::msg_send![native, orderOut: std::ptr::null::<objc2::runtime::AnyObject>()];
        }
        return;
    }

    // Keep an OS task-switcher entry when a global restore path is uncertain.
    let _ = has_restore_shortcut;
    window.minimize_window();
}

pub(crate) fn show(window: &Window) {
    #[cfg(target_os = "windows")]
    if let Ok(hwnd) = win32_handle(window) {
        use windows::Win32::UI::WindowsAndMessaging::{IsIconic, SW_RESTORE, SW_SHOW, ShowWindow};
        // SW_SHOW also recovers a window removed from the taskbar by SW_HIDE.
        unsafe {
            let command = if IsIconic(hwnd).as_bool() {
                SW_RESTORE
            } else {
                SW_SHOW
            };
            let _ = ShowWindow(hwnd, command);
        }
    }

    #[cfg(target_os = "macos")]
    if let Ok(native) = appkit_window(window) {
        unsafe {
            let _: () = objc2::msg_send![native, makeKeyAndOrderFront: std::ptr::null::<objc2::runtime::AnyObject>()];
        }
    }

    window.activate_window();
}

pub(crate) fn start_drag(window: &Window) {
    #[cfg(target_os = "windows")]
    if let Ok(hwnd) = win32_handle(window) {
        use windows::Win32::{
            Foundation::WPARAM,
            UI::{
                Input::KeyboardAndMouse::ReleaseCapture,
                WindowsAndMessaging::{HTCAPTION, SendMessageW, WM_NCLBUTTONDOWN},
            },
        };
        // Start the standard Windows move loop from the custom header.
        unsafe {
            let _ = ReleaseCapture();
            let _ = SendMessageW(
                hwnd,
                WM_NCLBUTTONDOWN,
                Some(WPARAM(HTCAPTION as usize)),
                None,
            );
        }
        return;
    }

    window.start_window_move();
}

#[cfg(target_os = "windows")]
pub(crate) fn set_top(window: &Window, pinned: bool) -> Result<(), String> {
    use windows::Win32::UI::WindowsAndMessaging::{
        HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
    };
    let hwnd = win32_handle(window)?;
    let z_order = if pinned { HWND_TOPMOST } else { HWND_NOTOPMOST };
    // The operation changes only the z-order of the current application window.
    unsafe {
        SetWindowPos(
            hwnd,
            Some(z_order),
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        )
    }
    .map_err(|error| error.to_string())
}

#[cfg(target_os = "macos")]
pub(crate) fn set_top(window: &Window, pinned: bool) -> Result<(), String> {
    let native = appkit_window(window)?;
    let level = if pinned { 3isize } else { 0isize };
    // NSFloatingWindowLevel and NSNormalWindowLevel, respectively.
    unsafe {
        let _: () = objc2::msg_send![native, setLevel: level];
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub(crate) fn set_top(window: &Window, pinned: bool) -> Result<(), String> {
    use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt as _, EventMask};

    fn request(window_id: u32, pinned: bool) -> Result<(), Box<dyn std::error::Error>> {
        let (connection, _) = x11rb::connect(None)?;
        let state = connection
            .intern_atom(false, b"_NET_WM_STATE")?
            .reply()?
            .atom;
        let above = connection
            .intern_atom(false, b"_NET_WM_STATE_ABOVE")?
            .reply()?
            .atom;
        let root = connection.get_geometry(window_id)?.reply()?.root;
        let event =
            ClientMessageEvent::new(32, window_id, state, [u32::from(pinned), above, 0, 1, 0]);
        connection
            .send_event(
                false,
                root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                event,
            )?
            .check()?;
        Ok(())
    }

    let handle = HasWindowHandle::window_handle(window).map_err(|error| error.to_string())?;
    let window_id = match handle.as_raw() {
        RawWindowHandle::Xlib(handle) => handle.window as u32,
        RawWindowHandle::Xcb(handle) => handle.window.get(),
        _ => return Err("当前 Wayland 会话没有通用置顶接口".into()),
    };
    request(window_id, pinned).map_err(|error| error.to_string())
}

#[cfg(target_os = "windows")]
pub(crate) fn clipboard_version() -> Option<u64> {
    // Reading the sequence number does not access the clipboard contents.
    let sequence = unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() };
    (sequence != 0).then_some(u64::from(sequence))
}

#[cfg(target_os = "macos")]
pub(crate) fn clipboard_version() -> Option<u64> {
    Some(objc2_app_kit::NSPasteboard::generalPasteboard().changeCount() as u64)
}

#[cfg(target_os = "windows")]
pub(super) fn win32_handle(window: &Window) -> Result<windows::Win32::Foundation::HWND, String> {
    let handle = HasWindowHandle::window_handle(window).map_err(|error| error.to_string())?;
    match handle.as_raw() {
        RawWindowHandle::Win32(handle) => {
            Ok(windows::Win32::Foundation::HWND(handle.hwnd.get() as _))
        }
        _ => Err("没有 Windows 窗口句柄".into()),
    }
}

#[cfg(target_os = "macos")]
pub(super) fn appkit_window(window: &Window) -> Result<*mut objc2::runtime::AnyObject, String> {
    let handle = HasWindowHandle::window_handle(window).map_err(|error| error.to_string())?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return Err("没有 AppKit 窗口句柄".into());
    };
    // The pointer is GPUI's live NSView, and AppKit calls run on the main thread.
    let view = handle.ns_view.as_ptr().cast::<objc2::runtime::AnyObject>();
    let native: *mut objc2::runtime::AnyObject = unsafe { objc2::msg_send![view, window] };
    if native.is_null() {
        Err("AppKit 窗口暂不可用".into())
    } else {
        Ok(native)
    }
}
