use super::{
    Demo, Entry, Layout, Practice, Route,
    browse::{CHAPTERS, Nav, View},
};
use crate::{
    i18n::{self, rtl, tr},
    ui::{
        Palette,
        components::{button::Button, tour::RouteButton},
    },
};
use gpui::{Context, Div, Window, div, prelude::*};

impl Practice {
    pub(crate) fn reopen(&mut self, entry: Entry, w: &mut Window, cx: &mut Context<Self>) {
        // An unsuccessful Add can leave a retry notice without any samples.
        if self.notice.is_some() || self.result.is_some() || self.samples.is_some() || self.busy() {
            return;
        }
        if entry == Entry::Setup {
            self.configure(w, cx);
            return;
        }
        if matches!(self.route, Route::Languages { .. }) {
            return;
        }
        if matches!(self.route, Route::Welcome | Route::Language | Route::Theme) {
            self.route = Route::Touring;
            w.focus(&self.focus, cx);
            cx.notify();
        }
        match entry {
            Entry::Zip => self.navigate(Nav::Practice, w, cx),
            Entry::Catalog => self.navigate(Nav::Catalog, w, cx),
            Entry::Quick if self.book.view != View::Guide || !self.book.short => {
                self.navigate(Nav::Quick, w, cx)
            }
            _ => {}
        }
    }

    pub(super) fn navigate(&mut self, nav: Nav, w: &mut Window, cx: &mut Context<Self>) {
        if self.route.initial() && self.book.view == View::Guide {
            if nav == Nav::Step(true) && self.book.pos + 1 == self.book.len() {
                self.configure(w, cx);
                return;
            }
            if nav == Nav::Step(false) && self.book.short && self.book.pos == 0 {
                self.demo = None;
                self.route = Route::Welcome;
                w.focus(&self.focus, cx);
                cx.notify();
                return;
            }
        }
        if self.samples.is_some() || self.busy() || !self.book.navigate(nav) {
            return;
        }
        self.notice = None;
        self.demo = None;
        self.play = nav != Nav::Back;
        match nav {
            Nav::Catalog => self.more_focused = self.more_focus.is_focused(w),
            Nav::Cycle(_) | Nav::Topic(_) => {
                cx.notify();
                return;
            }
            _ => {}
        }
        let focus = if nav == Nav::Back && self.book.view == View::Guide {
            if self.more_focused && !Layout::compact(w.viewport_size()) {
                &self.more_focus
            } else {
                &self.list_focus
            }
        } else {
            &self.focus
        };
        w.focus(focus, cx);
        cx.notify();
    }

    pub(super) fn browse_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let nav = match (self.book.view, key) {
            (View::Guide, "left" | "right") => Nav::Step((key == "right") != rtl()),
            (View::Catalog(_), "up" | "down") => Nav::Cycle(key == "down"),
            (View::Catalog(_), "escape") => Nav::Back,
            (View::Exercise, "escape")
                if !self.busy() && self.samples.is_none() && self.book.can_return() =>
            {
                Nav::Back
            }
            _ => return false,
        };
        self.navigate(nav, w, cx);
        true
    }

    fn route(
        layout: Layout<'_>,
        action: RouteButton,
        catalog: bool,
        primary: bool,
        cx: &Context<Self>,
    ) -> Button {
        let nav = match action {
            RouteButton::Previous => Nav::Step(false),
            RouteButton::Continue | RouteButton::Next => Nav::Step(true),
            RouteButton::Quick => Nav::Quick,
            RouteButton::Full => Nav::Full,
            RouteButton::Try => Nav::Practice,
        };
        layout
            .route(action, catalog, primary)
            .on_click(cx.listener(move |v, _, w, cx| v.navigate(nav, w, cx)))
    }

    fn skip(
        &self,
        layout: Layout<'_>,
        cx: &Context<Self>,
    ) -> Option<crate::ui::components::button::Control> {
        self.route.initial().then(|| {
            layout
                .setup_link("setup-skip")
                .on_click(cx.listener(|v, _, w, cx| v.finish_tour(w, cx)))
        })
    }

    pub(super) fn catalog(
        &self,
        topic: usize,
        layout: Layout<'_>,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let shake = crate::platform::shake_available(cx);
        let back = layout
            .catalog_back()
            .on_click(cx.listener(|v, _, w, cx| v.navigate(Nav::Back, w, cx)));
        let topics = self
            .book
            .chapters
            .iter()
            .map(|&n| {
                layout
                    .topic(colors, n, tr(CHAPTERS[n]), n == topic)
                    .on_click(cx.listener(move |v, _, w, cx| v.navigate(Nav::Topic(n), w, cx)))
            })
            .collect();
        let items = self
            .book
            .full
            .iter()
            .enumerate()
            .filter(|(_, (n, _))| *n == topic)
            .map(|(i, (_, lesson))| {
                layout
                    .lesson(colors, i, number(i + 1), tr(lesson.resolve(shake).title))
                    .on_click(cx.listener(move |v, _, w, cx| v.navigate(Nav::Jump(i), w, cx)))
            })
            .collect();
        let actions = [RouteButton::Quick, RouteButton::Full, RouteButton::Try]
            .map(|a| Self::route(layout, a, true, matches!(a, RouteButton::Full), cx));
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(layout.catalog_header(colors, back, self.skip(layout, cx)))
            .child(layout.catalog(colors, topics, items, actions))
    }

    pub(super) fn guide(&mut self, colors: Palette, w: &mut Window, cx: &mut Context<Self>) -> Div {
        use RouteButton::*;
        let layout = Layout::new(w.viewport_size(), &self.labels);
        let Some((topic, lesson)) = self.book.current() else {
            return self.catalog(0, layout, colors, cx);
        };
        let shake = crate::platform::shake_available(cx);
        let lesson = lesson.resolve(shake);
        let skip = self.skip(layout, cx);
        let demo = self
            .demo
            .get_or_insert_with(|| cx.new(|cx| Demo::new(w, cx, lesson.scene, self.play)));
        demo.update(cx, |v, _| v.gesture(shake));
        let replay = (!cx.reduce_motion() && lesson.scene.duration() > 0).then_some(&*demo);
        let count = i18n::tour_label(
            "tour-explore-ui-count",
            &[("count", number(self.book.full.len()))],
        );
        let list = layout
            .catalog_button(count.clone(), &self.list_focus)
            .on_click(cx.listener(|v, _, w, cx| v.navigate(Nav::Catalog, w, cx)));
        let close = layout
            .close()
            .on_click(cx.listener(|v, _, w, cx| v.exit(w, cx)));
        let header = layout.browse_header(list, close, replay, skip);
        let hero = layout.hero(colors, demo.clone()).child(header);
        let short = self.book.short;
        let label = if short {
            i18n::tour_label("tour-explore-ui-more", &[("name", tr(CHAPTERS[topic]))])
        } else {
            format!("{}  ·  {count}", tr(CHAPTERS[topic]))
        };
        let more = layout
            .more(label, &self.more_focus)
            .map(|el| el.on_click(cx.listener(|v, _, w, cx| v.navigate(Nav::Catalog, w, cx))));
        let body = div()
            .flex()
            .flex_col()
            .items_center()
            .min_h_0()
            .flex_1()
            .id("tour-guide")
            .overflow_y_scroll()
            .child(hero)
            .child(layout.message(colors, lesson.title, tr(lesson.hint), false))
            .children(more);
        let n = self.book.pos + 1;
        let total = self.book.len();
        let position = i18n::tour_label(
            "tour-explore-ui-position",
            &[("current", number(n)), ("total", number(total))],
        );
        let label = format!(
            "{}  ·  {position}",
            tr(if short {
                "tour-explore-ui-quick"
            } else {
                "tour-explore-ui-full"
            })
        );
        let leading = if n > 1 || (short && self.route.initial()) {
            Previous
        } else if short {
            Try
        } else {
            Quick
        };
        let trailing = if n != total {
            Next
        } else if self.route.initial() {
            Continue
        } else {
            Try
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(body)
            .child(layout.browse_footer(
                colors,
                (label, n, total),
                Self::route(layout, leading, false, false, cx),
                Self::route(layout, trailing, false, true, cx),
            ))
    }
}

fn number(n: usize) -> String {
    let s = n.to_string();
    if i18n::locale() == "fa" {
        s.bytes()
            .map(|b| char::from_u32('۰' as u32 + u32::from(b - b'0')).unwrap())
            .collect()
    } else {
        s
    }
}
