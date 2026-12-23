use super::icons::{ALERT, LEFT, RIGHT};
use super::{Palette, State};
use rune::{
    Color, El, Icon, ScrollSpec, TextEdit, TextStyle, Tx, col, el, icon, row, text, text_input,
};

/// Space between a page heading and its content.
pub(super) const PAGE_GAP: f32 = 16.;
/// Widest a page of questions gets.
pub(super) const FORM: f32 = 600.;
/// Shared width of trailing row actions and the status that replaces them.
pub(super) const SLOT: f32 = 128.;
/// Padding inside a control. Column labels use it to line up with the text.
pub(super) const INSET: f32 = 10.;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum ButtonStyle {
    /// The one action a screen is for.
    Primary,
    Secondary,
    /// Text that shows its shape under the pointer.
    Quiet,
    Danger,
}

pub(super) fn txt(t: impl Into<String>, size: f32, weight: f32, c: Color) -> El {
    text(t.into()).font(TextStyle::new(size, weight)).color(c)
}

pub(super) fn flex() -> El {
    el().grow(1.)
}

pub(super) fn counted(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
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

    /// Text that runs over several lines.
    pub(super) fn prose(&self, t: impl Into<String>) -> El {
        text(t.into())
            .font(TextStyle::new(13., 400.).lh(19.))
            .color(self.muted)
            .wrap()
    }

    pub(super) fn small(&self, t: impl Into<String>) -> El {
        txt(t, 12., 400., self.faint)
    }

    pub(super) fn heading(&self, t: impl Into<String>) -> El {
        text(t.into())
            .font(TextStyle::new(22., 600.).tracking(-0.3))
            .color(self.fg)
    }

    /// A state worth reading, such as Paused.
    pub(super) fn badge(&self, t: &str) -> El {
        row()
            .h(20.)
            .px(6.)
            .center_y()
            .radius(6.)
            .border(1., self.border)
            .child(txt(t, 12., 500., self.muted))
    }

    /// Bordered rows with hairlines between them.
    pub(super) fn block(&self, rows: impl IntoIterator<Item = El>) -> El {
        let mut block = col()
            .radius(8.)
            .border(1., self.border)
            .fill(self.surface)
            .clip_rounded(8.);
        for (i, row) in rows.into_iter().enumerate() {
            if i > 0 {
                block = block.child(self.line());
            }
            block = block.child(row);
        }
        block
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
            .gap(6.)
            .min_h(32.)
            .min_w(0.)
            // Hang the arrow, so the glyph starts where the content does.
            .ml(-9.)
            .child(self.icon_button(key, "Back to folders", &LEFT, f))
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
                self.icon_button(key, title, glyph, move |s, _| go(s, page))
            } else {
                el().size(32., 32.)
                    .center()
                    .child(icon(glyph, 16.).color(self.strong))
            }
        };
        row()
            .center_y()
            .child(step("prev", "Previous page", &LEFT, page.checked_sub(1)))
            .child(self.hint(format!("{} of {pages}", page + 1)))
            .child(step(
                "next",
                "Next page",
                &RIGHT,
                (page + 1 < pages).then_some(page + 1),
            ))
    }

    pub(super) fn empty(&self, title: &str, detail: &str) -> El {
        let mut empty = col()
            .grow(1.)
            .center()
            .gap(6.)
            .child(txt(title, 15., 600., self.fg));
        if !detail.is_empty() {
            empty = empty.child(self.prose(detail).align(rune::Align::Center).max_w(380.));
        }
        empty
    }

    /// Something went wrong and the user should read it.
    pub(super) fn notice(&self, key: &str, t: &str) -> El {
        row()
            .key(key.to_owned())
            .role("alert")
            .gap(10.)
            .px(12.)
            .py(8.)
            .radius(8.)
            .border(1., self.signal.alpha(0.4))
            .fill(self.signal.alpha(0.1))
            .child(icon(&ALERT, 16.).color(self.trouble))
            .child(
                text(t.to_owned())
                    .font(TextStyle::new(13., 500.).lh(18.))
                    .color(self.fg)
                    .grow(1.)
                    .min_w(0.)
                    .wrap()
                    .max_lines(2),
            )
    }

    /// Progress text in the place of the button it replaced.
    pub(super) fn pending(&self, t: &str) -> El {
        row().h(32.).px(12.).center_y().child(self.hint(t))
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
            .gap(8.)
            .radius(6.)
            .px(INSET)
            .h(32.)
            .hover(self.hover)
            .on_press(f)
    }

    pub(super) fn button(
        &self,
        key: impl Into<String>,
        title: &str,
        style: ButtonStyle,
        f: impl Fn(&mut State, &mut Tx) + 'static,
    ) -> El {
        let button = self.action(key, title, f).center().radius(8.);
        let (button, ink) = match style {
            ButtonStyle::Primary => (
                button.px(14.).fill(self.fg).hover_fill(self.ink_hover),
                self.on_ink,
            ),
            ButtonStyle::Secondary => (
                button.px(12.).fill(self.raised).border(1., self.border),
                self.fg,
            ),
            ButtonStyle::Quiet => (button, self.muted),
            ButtonStyle::Danger => (
                button
                    .px(12.)
                    .fill(self.signal.alpha(0.1))
                    .border(1., self.signal.alpha(0.4)),
                self.trouble,
            ),
        };
        button.child(txt(title, 13., 600., ink))
    }

    /// A glyph alone. The tooltip and the label say what it does.
    pub(super) fn icon_button(
        &self,
        key: impl Into<String>,
        title: &str,
        glyph: &'static Icon,
        f: impl Fn(&mut State, &mut Tx) + 'static,
    ) -> El {
        self.action(key, title, f)
            .help(title)
            .center()
            .px(0.)
            .w(32.)
            .hover_group()
            .child(icon(glyph, 16.).color(self.muted).group_color(self.fg))
    }

    pub(super) fn dialog(&self, key: &str, title: &str) -> El {
        col()
            .key(key.to_owned())
            .role("dialog")
            .label(title)
            .radius(8.)
            .border(1., self.strong)
            .fill(self.raised)
            .shadow(8., 24., self.shadow)
    }

    /// `quiet` dims a switch whose folder is paused. The choice still stands.
    pub(super) fn switch(
        &self,
        key: String,
        label: String,
        on: bool,
        quiet: bool,
        press: impl Fn(&mut State) + 'static,
    ) -> El {
        let track = el()
            .size(36., 20.)
            .radius(10.)
            .fill(match (on, quiet) {
                (true, false) => self.fg,
                (true, true) => self.faint,
                (false, _) => self.border,
            })
            .child(
                el().size(16., 16.)
                    .radius(8.)
                    .fill(if on { self.on_ink } else { self.thumb })
                    .absolute(if on { 18. } else { 2. }, 2.),
            );
        el().key(key)
            .role("switch")
            .label(label)
            .checked(on)
            .focusable(true)
            .press_on_return()
            .size(44., 32.)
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
            .placeholder(placeholder, self.faint)
            .color(self.fg)
            .on_edit(edit)
            .on_submit(submit)
            .grow(1.)
            .min_w(0.)
            .h(40.)
            .padding(11.)
            .radius(8.)
            .border(1., self.border)
            .fill(self.input)
    }
}
