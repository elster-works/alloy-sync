use super::icons::{ALERT, LEFT, RIGHT};
use super::{Palette, State};
use rune::{
    Color, El, Icon, ScrollSpec, TextEdit, TextStyle, Tx, col, el, icon, row, text, text_input,
};

/// Space between a page heading and its content.
pub(super) const PAGE_GAP: f32 = 14.;
/// Shared width of trailing row actions and the status that replaces them.
pub(super) const SLOT: f32 = 134.;

pub(super) enum ButtonStyle {
    Primary,
    Secondary,
}

pub(super) fn txt(t: impl Into<String>, size: f32, weight: f32, c: Color) -> El {
    text(t.into()).font(TextStyle::new(size, weight)).color(c)
}

pub(super) fn flex() -> El {
    el().grow(1.)
}

pub(super) fn scroll_list(key: impl Into<String>) -> El {
    col()
        .key(key.into())
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
}

impl Palette {
    pub(super) fn label(&self, t: impl Into<String>) -> El {
        txt(t, 13., 500., self.fg)
    }

    pub(super) fn hint(&self, t: impl Into<String>) -> El {
        txt(t, 13., 400., self.muted)
    }

    pub(super) fn heading(&self, t: impl Into<String>) -> El {
        txt(t, 20., 600., self.fg)
    }

    pub(super) fn badge(&self, t: &str) -> El {
        el().px(7.)
            .py(2.)
            .radius(6.)
            .fill(self.button)
            .child(txt(t, 12., 500., self.secondary))
    }

    /// Back arrow and page title for views below Folders.
    pub(super) fn back_heading_to(
        &self,
        key: &str,
        title: impl Into<String>,
        f: impl Fn(&mut State, &mut Tx) + 'static,
    ) -> El {
        row()
            .center_y()
            .gap(10.)
            .min_w(0.)
            .child(self.ghost_icon(key, "Back to folders", &LEFT, 18., f))
            .child(
                self.heading(title)
                    .min_w(0.)
                    .shrink_by(1.)
                    .truncate_middle(),
            )
    }

    /// Previous and next controls. A disabled direction stays in place.
    pub(super) fn pager(&self, page: usize, pages: usize, go: fn(&mut State, usize)) -> El {
        let step = |key: &str, title: &str, glyph: &'static Icon, target: Option<usize>| {
            if let Some(page) = target {
                self.ghost_icon(key, title, glyph, 16., move |s, _| go(s, page))
            } else {
                el().size(36., 36.)
                    .center()
                    .child(icon(glyph, 16.).color(self.track))
            }
        };
        row()
            .center_y()
            .gap(4.)
            .child(step("prev", "Previous page", &LEFT, page.checked_sub(1)))
            .child(self.hint(format!("{} / {pages}", page + 1)))
            .child(step(
                "next",
                "Next page",
                &RIGHT,
                (page + 1 < pages).then_some(page + 1),
            ))
    }

    pub(super) fn empty(&self, glyph: &'static Icon, t: &str) -> El {
        col()
            .grow(1.)
            .center()
            .gap(12.)
            .child(icon(glyph, 32.).color(self.muted))
            .child(self.hint(t))
    }

    /// Something went wrong and the user should read it.
    pub(super) fn notice(&self, key: &str, t: &str) -> El {
        row()
            .key(key.to_owned())
            .gap(10.)
            .px(12.)
            .py(9.)
            .radius(8.)
            .fill(self.warning.alpha(0.12))
            .child(icon(&ALERT, 16.).color(self.warning))
            .child(
                txt(t, 13., 500., self.warning)
                    .grow(1.)
                    .min_w(0.)
                    .wrap()
                    .max_lines(2),
            )
    }

    /// Progress text in the place of the row action it replaced.
    pub(super) fn pending(&self, t: &str) -> El {
        row().w(SLOT).h(36.).center().child(self.hint(t))
    }

    pub(super) fn line(&self) -> El {
        el().h(1.).w_full().fill(self.border)
    }

    pub(super) fn action(
        &self,
        key: impl Into<String>,
        title: &str,
        f: impl Fn(&mut State, &mut Tx) + 'static,
    ) -> El {
        row()
            .key(key.into())
            .label(title)
            .role("button")
            .focusable(true)
            .press_on_return()
            .center_y()
            .gap(9.)
            .radius(8.)
            .px(12.)
            .h(36.)
            .hover(self.hover)
            .on_press(f)
    }

    pub(super) fn button(
        &self,
        key: &str,
        title: &str,
        style: ButtonStyle,
        ic: &'static Icon,
        f: impl Fn(&mut State, &mut Tx) + 'static,
    ) -> El {
        let (ink, fill, hover) = match style {
            ButtonStyle::Primary => (self.on_accent, self.accent, self.accent_hover),
            ButtonStyle::Secondary => (self.fg, self.button, self.strong),
        };
        self.action(key, title, f)
            .center()
            .fill(fill)
            .hover(hover)
            .child(icon(ic, 16.).color(ink))
            .child(txt(title, 13., 600., ink))
    }

    pub(super) fn ghost_icon(
        &self,
        key: impl Into<String>,
        title: &str,
        glyph: &'static Icon,
        size: f32,
        f: impl Fn(&mut State, &mut Tx) + 'static,
    ) -> El {
        self.action(key, title, f)
            .center()
            .px(0.)
            .w(36.)
            .hover_group()
            .child(icon(glyph, size).color(self.secondary).group_color(self.fg))
    }

    pub(super) fn dialog(&self, key: &str, title: &str) -> El {
        col()
            .key(key.to_owned())
            .role("dialog")
            .label(title)
            .radius(12.)
            .border(1., self.strong)
            .fill(self.popup)
            .shadow(8., 24., self.shadow)
    }

    pub(super) fn switch(
        &self,
        key: String,
        label: String,
        on: bool,
        paused: bool,
        press: impl Fn(&mut State) + 'static,
    ) -> El {
        let track = el()
            .size(36., 21.)
            .radius(11.)
            .fill(if on && paused {
                self.paused
            } else if on {
                self.accent
            } else {
                self.track
            })
            .hover_brightness(1.15)
            .child(
                el().size(15., 15.)
                    .radius(8.)
                    .fill(if on { self.on_accent } else { Color::WHITE })
                    .absolute(if on { 18. } else { 3. }, 3.),
            );
        el().key(key)
            .role("switch")
            .label(label)
            .checked(on)
            .focusable(true)
            .press_on_return()
            .size(36., 36.)
            .center()
            .radius(8.)
            .on_press(press)
            .child(track)
    }

    pub(super) fn field(
        &self,
        key: &str,
        label: &str,
        placeholder: &str,
        value: &TextEdit,
        edit: fn(&mut State) -> &mut TextEdit,
        submit: fn(&mut State, &mut Tx),
    ) -> El {
        // Keep the padding inside the editable area so the whole field
        // accepts clicks and gets the focus outline.
        text_input(value, TextStyle::new(14., 400.))
            .key(key.to_owned())
            .label(label)
            .placeholder(placeholder, self.muted)
            .color(self.fg)
            .on_edit(edit)
            .on_submit(submit)
            .grow(1.)
            .min_w(0.)
            .h(42.)
            .padding(12.)
            .radius(8.)
            .border(1., self.strong)
            .fill(self.input)
    }
}
