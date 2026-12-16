use super::{Palette, State};
use rune::{
    Color, El, Icon, ScrollSpec, TextEdit, TextStyle, Tx, col, el, icon, row, text, text_input,
};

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
            .hover(Color::TRANSPARENT)
            .hover_group()
            .child(icon(glyph, size).color(self.muted).group_color(self.fg))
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
        el().key(key)
            .role("switch")
            .label(label)
            .checked(on)
            .focusable(true)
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
            .on_press(press)
            .child(
                el().size(15., 15.)
                    .radius(8.)
                    .fill(if on { self.on_accent } else { Color::WHITE })
                    .absolute(if on { 18. } else { 3. }, 3.),
            )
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
        let input = text_input(value, TextStyle::new(14., 400.))
            .key(key.to_owned())
            .label(label)
            .placeholder(placeholder, self.muted)
            .color(self.fg)
            .on_edit(edit)
            .on_submit(submit);
        row()
            .center_y()
            .grow(1.)
            .min_w(0.)
            .h(41.)
            .px(12.)
            .radius(8.)
            .border(1., self.strong)
            .fill(self.input)
            .child(input.grow(1.).min_w(0.))
    }
}
