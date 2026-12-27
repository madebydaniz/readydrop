use super::{Area, Rect};
use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON},
        WindowsAndMessaging::{
            GetCursorPos, GetSystemMetrics, GetWindowRect, SM_SWAPBUTTON, SWP_NOACTIVATE,
            SWP_NOZORDER, SetWindowPos,
        },
    },
};

// GetAsyncKeyState reports physical buttons, even for a swapped primary.
fn primary_down(swapped: bool, key_state: impl FnOnce(i32) -> i16) -> bool {
    let key = if swapped { VK_RBUTTON } else { VK_LBUTTON };
    key_state(key.0.into()) < 0
}

#[test]
fn drag_follows_the_logical_primary_button() {
    for swapped in [false, true] {
        for (left, right) in [(false, false), (true, false), (false, true), (true, true)] {
            let down = primary_down(swapped, |key| {
                let held = if key == i32::from(VK_LBUTTON.0) {
                    left
                } else {
                    assert_eq!(key, i32::from(VK_RBUTTON.0));
                    right
                };
                if held { i16::MIN } else { 1 }
            });
            assert_eq!(down, if swapped { right } else { left });
        }
    }
}

fn rect(r: RECT) -> Rect {
    Rect {
        x: r.left.into(),
        y: r.top.into(),
        w: (r.right - r.left).into(),
        h: (r.bottom - r.top).into(),
    }
}

pub(super) struct Host(HWND);
impl Host {
    pub fn new(w: &Window) -> Option<Self> {
        let RawWindowHandle::Win32(h) = HasWindowHandle::window_handle(w).ok()?.as_raw() else {
            return None;
        };
        Some(Self(HWND(h.hwnd.get() as *mut _)))
    }
    pub fn current(&self) -> Option<(Rect, Area)> {
        let mut r = RECT::default();
        unsafe { GetWindowRect(self.0, &mut r) }.ok()?;
        let r = rect(r);
        Some((r, self.at(r.center())?))
    }
    pub fn at(&self, (x, y): (f64, f64)) -> Option<Area> {
        let point = POINT {
            x: x.round() as i32,
            y: y.round() as i32,
        };
        let h = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        unsafe { GetMonitorInfoW(h, &mut info) }
            .as_bool()
            .then_some(())?;
        let (mut dx, mut dy) = (0, 0);
        unsafe { GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) }.ok()?;
        Some(Area {
            bounds: rect(info.rcWork),
            units: f64::from(dx) / 96.,
            grid: 1.,
        })
    }
    pub fn pointer(&self) -> Option<((f64, f64), bool)> {
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) }.ok()?;
        let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
        let down = primary_down(swapped, |key| unsafe { GetAsyncKeyState(key) });
        Some(((p.x.into(), p.y.into()), down))
    }
    pub fn apply(&self, r: Rect, _alpha: f64) {
        let _ = unsafe {
            SetWindowPos(
                self.0,
                None,
                r.x as i32,
                r.y as i32,
                r.w as i32,
                r.h as i32,
                SWP_NOACTIVATE | SWP_NOZORDER,
            )
        };
    }
}
