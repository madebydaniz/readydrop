use super::{Area, Rect};
use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::{
    connection::Connection,
    protocol::{
        randr::ConnectionExt as _,
        xproto::{AtomEnum, ConfigureWindowAux, ConnectionExt as _, KeyButMask},
    },
    rust_connection::RustConnection,
};

pub(super) struct Host {
    conn: RustConnection,
    id: u32,
    root: u32,
    scale: f64,
    desktop: u32,
    work: u32,
}

impl Host {
    pub fn new(w: &Window) -> Option<Self> {
        // Wayland deliberately delegates positioning to the compositor.
        let RawWindowHandle::Xcb(h) = HasWindowHandle::window_handle(w).ok()?.as_raw() else {
            return None;
        };
        let id = h.window.get();
        let (conn, _) = x11rb::connect(None).ok()?;
        let root = conn.get_geometry(id).ok()?.reply().ok()?.root;
        let atom = |name: &[u8]| Some(conn.intern_atom(false, name).ok()?.reply().ok()?.atom);
        if let (Some(state), Some(above)) = (atom(b"_NET_WM_STATE"), atom(b"_NET_WM_STATE_ABOVE")) {
            use x11rb::protocol::xproto::{ClientMessageEvent, EventMask, MapState, PropMode};
            use x11rb::wrapper::ConnectionExt as _;
            // A withdrawn window supplies initial state. The WM owns it once mapped.
            if conn.get_window_attributes(id).ok()?.reply().ok()?.map_state == MapState::UNMAPPED {
                let _ =
                    conn.change_property32(PropMode::APPEND, id, state, AtomEnum::ATOM, &[above]);
            } else {
                let request = ClientMessageEvent::new(32, id, state, [1, above, 0, 1, 0]);
                let _ = conn.send_event(
                    false,
                    root,
                    EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT,
                    request,
                );
            }
            let _ = conn.flush();
        }
        let desktop = atom(b"_NET_CURRENT_DESKTOP")?;
        let work = atom(b"_NET_WORKAREA")?;
        Some(Self {
            conn,
            id,
            root,
            scale: w.scale_factor().into(),
            desktop,
            work,
        })
    }

    pub fn current(&self) -> Option<(Rect, Area)> {
        let size = self.conn.get_geometry(self.id).ok()?;
        let offset = self
            .conn
            .translate_coordinates(self.id, self.root, 0, 0)
            .ok()?;
        let size = size.reply().ok()?;
        let offset = offset.reply().ok()?;
        let r = Rect {
            x: offset.dst_x.into(),
            y: offset.dst_y.into(),
            w: size.width.into(),
            h: size.height.into(),
        };
        Some((r, self.at(r.center())?))
    }

    fn monitor(&self, p: (f64, f64)) -> Option<Rect> {
        let monitors = self
            .conn
            .randr_get_monitors(self.root, true)
            .ok()?
            .reply()
            .ok()?;
        monitors
            .monitors
            .into_iter()
            .map(|m| Rect {
                x: m.x.into(),
                y: m.y.into(),
                w: m.width.into(),
                h: m.height.into(),
            })
            .min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
    }

    fn work_area(&self) -> Option<Rect> {
        let read = |atom, n| {
            self.conn
                .get_property(false, self.root, atom, AtomEnum::CARDINAL, 0, n)
                .ok()
        };
        let desktop = read(self.desktop, 1)?;
        let work = read(self.work, 4096)?;
        let index = desktop
            .reply()
            .ok()?
            .value32()
            .and_then(|mut v| v.next())
            .unwrap_or_default();
        let reply = work.reply().ok()?;
        let mut values = reply.value32()?.skip((index as usize).checked_mul(4)?);
        Some(Rect {
            x: (values.next()? as i32).into(),
            y: (values.next()? as i32).into(),
            w: values.next()?.into(),
            h: values.next()?.into(),
        })
    }

    pub fn at(&self, p: (f64, f64)) -> Option<Area> {
        let monitor = self.monitor(p).or_else(|| {
            let root = self.conn.get_geometry(self.root).ok()?.reply().ok()?;
            Some(Rect {
                x: 0.,
                y: 0.,
                w: root.width.into(),
                h: root.height.into(),
            })
        })?;
        let bounds = self
            .work_area()
            .and_then(|r| monitor.intersection(r))
            .unwrap_or(monitor);
        Some(Area {
            bounds,
            units: self.scale,
            grid: 1.,
        })
    }

    pub fn pointer(&self) -> Option<((f64, f64), bool)> {
        let p = self.conn.query_pointer(self.root).ok()?.reply().ok()?;
        Some((
            (p.root_x.into(), p.root_y.into()),
            p.mask.contains(KeyButMask::BUTTON1),
        ))
    }
    pub fn apply(&self, r: Rect, _alpha: f64) {
        let cfg = ConfigureWindowAux::new()
            .x(r.x as i32)
            .y(r.y as i32)
            .width(r.w as u32)
            .height(r.h as u32);
        let _ = self.conn.configure_window(self.id, &cfg);
        let _ = self.conn.flush();
    }
}
