use gpui::{App, Bounds, Pixels, Size, Window, point, px, size};

pub(crate) fn initial_bounds(desired: Size<Pixels>, cx: &App) -> Bounds<Pixels> {
    cx.primary_display()
        .map(|display| display.visible_bounds())
        .filter(|work_area| work_area.size.width > px(0.) && work_area.size.height > px(0.))
        .map_or_else(
            || Bounds::centered(None, desired, cx),
            |work_area| centered_in(desired, work_area),
        )
}

fn centered_in(desired: Size<Pixels>, work_area: Bounds<Pixels>) -> Bounds<Pixels> {
    let size = size(
        desired.width.min(work_area.size.width),
        desired.height.min(work_area.size.height),
    );
    Bounds {
        origin: point(
            work_area.origin.x + (work_area.size.width - size.width) / 2.,
            work_area.origin.y + (work_area.size.height - size.height) / 2.,
        ),
        size,
    }
}

fn header_visible(frame: Bounds<Pixels>, work_area: Bounds<Pixels>, scale: f32) -> bool {
    let header = Bounds {
        size: size(frame.size.width, frame.size.height.min(px(44. * scale))),
        ..frame
    };
    let visible = header.intersect(&work_area).size;
    visible.width >= px(75. * scale) && visible.height >= px(21. * scale)
}

#[cfg(windows)]
pub(crate) fn recover_window_position(window: &Window, _: &App) {
    use windows::Win32::{
        Foundation::RECT,
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect},
        UI::WindowsAndMessaging::{
            GetWindowRect, IsIconic, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
        },
    };
    let Ok(hwnd) = super::window::win32_handle(window) else {
        return;
    };
    let mut frame = RECT::default();
    let scale = window.scale_factor();
    // Monitor work areas and placement are both in native pixels on Windows.
    unsafe {
        if IsIconic(hwnd).as_bool() || GetWindowRect(hwnd, &mut frame).is_err() {
            return;
        }
        let mut header = frame;
        header.bottom = header.bottom.min(header.top + (44. * scale).round() as i32);
        let monitor = MonitorFromRect(&header, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return;
        }
        let bounds = |rect: RECT| Bounds {
            origin: point(px(rect.left as f32), px(rect.top as f32)),
            size: size(
                px((rect.right - rect.left) as f32),
                px((rect.bottom - rect.top) as f32),
            ),
        };
        let (frame, work_area) = (bounds(frame), bounds(info.rcWork));
        if header_visible(frame, work_area, scale) {
            return;
        }
        let next = centered_in(frame.size, work_area);
        let _ = SetWindowPos(
            hwnd,
            None,
            f32::from(next.origin.x).round() as i32,
            f32::from(next.origin.y).round() as i32,
            f32::from(next.size.width).round() as i32,
            f32::from(next.size.height).round() as i32,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn recover_window_position(window: &Window, cx: &App) {
    let displays = cx.displays();
    if !displays.is_empty()
        && !displays
            .iter()
            .any(|display| header_visible(window.bounds(), display.visible_bounds(), 1.))
        && let Ok(native) = super::window::appkit_window(window)
    {
        // AppKit chooses the active screen and constrains the native window to it.
        unsafe {
            let _: () = objc2::msg_send![native, center];
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn recover_window_position(window: &Window, cx: &App) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use x11rb::{
        connection::Connection as _,
        protocol::xproto::{ConfigureWindowAux, ConnectionExt as _},
    };

    let id = match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Xlib(handle)) => handle.window as u32,
        Ok(RawWindowHandle::Xcb(handle)) => handle.window.get(),
        // Wayland leaves placement to the compositor.
        _ => return,
    };
    let frame = window.bounds();
    if cx
        .displays()
        .iter()
        .any(|display| header_visible(frame, display.visible_bounds(), 1.))
    {
        return;
    }
    let Some(primary) = cx.primary_display() else {
        return;
    };
    let next = centered_in(frame.size, primary.visible_bounds());
    let scale = window.scale_factor();
    if let Ok((connection, _)) = x11rb::connect(None) {
        let _ = connection.configure_window(
            id,
            &ConfigureWindowAux::new()
                .x((f32::from(next.origin.x) * scale).round() as i32)
                .y((f32::from(next.origin.y) * scale).round() as i32),
        );
        let _ = connection.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds {
            origin: point(px(x), px(y)),
            size: size(px(width), px(height)),
        }
    }

    #[test]
    fn keeps_visible_windows_on_a_negative_origin_display() {
        let primary = rect(0., 0., 1440., 860.);
        let secondary = rect(-1280., 0., 1280., 760.);
        let frame = rect(-1170., 40., 980., 480.);
        assert!(header_visible(frame, secondary, 1.));
        assert!(!header_visible(frame, primary, 1.));
        let recovered = centered_in(frame.size, primary);
        assert_eq!(recovered.size, frame.size);
        assert!(header_visible(recovered, primary, 1.));
    }

    #[test]
    fn caps_an_oversized_window_and_ignores_a_tiny_visible_sliver() {
        let primary = rect(0., 32., 800., 580.);
        let frame = rect(787., 30., 1200., 900.);
        assert!(!header_visible(frame, primary, 1.));
        assert_eq!(centered_in(frame.size, primary), primary);
    }
}
