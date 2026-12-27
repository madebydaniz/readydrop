use super::Pickers;
use crate::ui::components::{button, theme::Palette};
use gpui::{
    App, Context, Div, KeyDownEvent, Pixels, Point, Window, anchored, deferred, div, prelude::*,
    px, rgb, rgba,
};

type Apply<T> = Box<dyn Fn(T, &mut Window, &mut App)>;
struct Popup<T: 'static> {
    items: &'static [(T, &'static str)],
    position: Point<Pixels>,
    current: usize,
    apply: Apply<T>,
}

pub(in crate::ui::components) struct ActionMenu<T: 'static> {
    pickers: Pickers,
    popup: Option<Popup<T>>,
}

impl<T> Default for ActionMenu<T> {
    fn default() -> Self {
        Self {
            pickers: Pickers::default(),
            popup: None,
        }
    }
}

impl<T: Copy + PartialEq + 'static> ActionMenu<T> {
    pub fn open(
        &mut self,
        items: &'static [(T, &'static str)],
        position: Point<Pixels>,
        apply: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
        _w: &Window,
        _cx: &App,
    ) {
        self.close();
        if items.is_empty() {
            return;
        }
        #[cfg(target_os = "macos")]
        if !_cx.is_test()
            && let Some(dismissal) =
                super::menu::choose_value(items, None, apply.clone(), position, _w, _cx)
        {
            self.pickers.dismissal.set(Some(dismissal));
            return;
        }
        self.popup = Some(Popup {
            items,
            position,
            current: 0,
            apply: Box::new(apply),
        });
    }

    pub fn close(&mut self) {
        self.popup = None;
    }

    fn choose(&mut self, index: usize, w: &mut Window, cx: &mut App) {
        if let Some(menu) = self.popup.take()
            && let Some(&(item, _)) = menu.items.get(index)
        {
            (menu.apply)(item, w, cx);
        }
    }

    pub fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut App) -> bool {
        let Some(menu) = self.popup.as_mut() else {
            return false;
        };
        let count = menu.items.len();
        match event.keystroke.key.as_str() {
            "up" => menu.current = (menu.current + count - 1) % count,
            "down" => menu.current = (menu.current + 1) % count,
            "home" => menu.current = 0,
            "end" => menu.current = count - 1,
            "enter" | "space" => {
                let current = menu.current;
                self.choose(current, w, cx);
            }
            _ => self.close(),
        }
        true
    }

    pub fn scope<V: 'static>(
        &self,
        root: Div,
        w: &Window,
        cx: &Context<V>,
        menu: fn(&mut V) -> &mut Self,
    ) -> Div {
        let root = self.pickers.scope(root);
        let Some(popup) = &self.popup else {
            return root;
        };
        let colors = Palette::window(w);
        let bounds = w.viewport_size();
        let body = div()
            .id("context-actions")
            .debug_selector(|| "context-actions".into())
            .occlude()
            .w(px(272.).min(bounds.width - px(14.)))
            .max_h(bounds.height - px(14.))
            .overflow_y_scroll()
            .p_1()
            .rounded(px(13.))
            .shadow_lg()
            .bg(rgb(colors.surface))
            .text_color(rgb(colors.text))
            .border_1()
            .border_color(rgba(colors.border))
            .on_mouse_down_out(cx.listener(move |v, _, _, cx| {
                menu(v).close();
                cx.notify()
            }))
            .children(popup.items.iter().enumerate().map(|(i, &(_, key))| {
                button::control(("context-action", i))
                    .aria_label(super::choice_label(key))
                    .debug_selector(move || format!("context-{key}"))
                    .w_full()
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(8.))
                    .when(crate::i18n::rtl(), |row| row.text_right())
                    .when(i == popup.current, |row| row.bg(rgba(colors.selected)))
                    .on_hover(cx.listener(move |v, hover, _, cx| {
                        if *hover && let Some(p) = &mut menu(v).popup {
                            p.current = i;
                            cx.notify()
                        }
                    }))
                    .child(super::choice_label(key))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        menu(v).choose(i, w, cx);
                        cx.stop_propagation();
                        cx.notify()
                    }))
            }));
        root.child(deferred(
            anchored()
                .position(popup.position)
                .snap_to_window_with_margin(px(7.))
                .child(body),
        ))
    }
}
