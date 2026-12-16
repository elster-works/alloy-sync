use super::Palette;
use super::icons::{ARROW, BROWSER, DOWN, LOGOUT, SERVER};
use super::primitives::{ButtonStyle, txt};
use crate::{Command, State};
use rune::{ColorScheme, El, Tx, col, el, icon, row};

fn hostname(origin: &str) -> &str {
    origin
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/')
}

fn connect(s: &mut State, _: &mut Tx) {
    if s.busy {
        return;
    }
    s.busy = true;
    s.login_error = None;
    s.error.clear();
    s.send(Command::Connect(s.url.text.clone()));
}

impl Palette {
    pub(super) fn account_button(&self, s: &State) -> El {
        let title = if s.busy {
            "Signing in…"
        } else if s.connected {
            hostname(&s.lib.instance)
        } else {
            "Connect to Alloy"
        };
        let mut trigger = self
            .action("connection", title, |s, tx| {
                s.account_open = true;
                if !s.busy && !s.connected {
                    tx.focus("url", false);
                }
            })
            .expanded(s.account_open)
            .has_popup(rune::HasPopup::Dialog)
            .controls("account")
            .max_w(204.)
            .min_w(0.)
            .px(10.)
            .gap(8.)
            .fill(if s.account_open {
                self.button
            } else {
                self.surface
            });
        if s.connected || s.busy {
            trigger = trigger.child(el().size(7., 7.).radius(4.).fill(if s.busy {
                self.accent
            } else {
                self.success
            }));
        } else {
            trigger = trigger.child(icon(&SERVER, 16.).color(self.accent));
        }
        trigger
            .child(
                txt(
                    title,
                    13.,
                    500.,
                    if s.connected { self.fg } else { self.accent },
                )
                .min_w(0.)
                .elide_middle(),
            )
            .child(icon(&DOWN, 14.).color(self.muted))
    }

    fn appearance(&self, s: &State) -> El {
        let mut choices = row()
            .role("radiogroup")
            .label("Appearance")
            .gap(3.)
            .padding(3.)
            .radius(9.)
            .fill(self.background);
        for (scheme, title, key) in [
            (ColorScheme::System, "System", "theme-system"),
            (ColorScheme::Light, "Light", "theme-light"),
            (ColorScheme::Dark, "Dark", "theme-dark"),
        ] {
            let active = s.appearance == scheme;
            choices = choices.child(
                self.action(key, title, move |s, tx| s.set_appearance(scheme, tx))
                    .role("radio")
                    .checked(active)
                    .grow(1.)
                    .center()
                    .h(30.)
                    .px(8.)
                    .fill(if active {
                        self.accent.alpha(0.12)
                    } else {
                        self.background
                    })
                    .child(txt(
                        title,
                        12.,
                        500.,
                        if active { self.accent } else { self.secondary },
                    )),
            );
        }
        choices
    }

    pub(super) fn account_panel(&self, s: &State) -> El {
        let panel = self
            .dialog("account", "Alloy account")
            .anchored_fit("connection", rune::Side::Bottom, rune::Align::End, 8.)
            .modal(true, |s: &mut State| s.account_open = false);
        if s.busy {
            return panel.w(336.).padding(14.).child(
                row()
                    .center_y()
                    .gap(10.)
                    .child(icon(&BROWSER, 23.).color(self.accent))
                    .child(
                        col()
                            .gap(4.)
                            .grow(1.)
                            .min_w(0.)
                            .child(self.label("Approve in your browser"))
                            .child(self.hint(hostname(&s.url.text)).elide_middle()),
                    )
                    .child(
                        self.action("cancel", "Cancel sign-in", |s, _| s.send(Command::Cancel))
                            .px(8.)
                            .child(self.hint("Cancel")),
                    ),
            );
        }
        if s.connected {
            let url = s.lib.instance.clone();
            return panel
                .w(242.)
                .padding(5.)
                .gap(2.)
                .child(
                    self.action("open-alloy", "Open Alloy", move |s, tx| {
                        s.account_open = false;
                        if tx.open_url(&url).is_err() {
                            s.error = "Could not open Alloy in your browser".into();
                        }
                    })
                    .child(icon(&ARROW, 16.).color(self.muted))
                    .child(self.label("Open Alloy")),
                )
                .child(
                    self.action("disconnect", "Sign out", |s, _| {
                        s.account_open = false;
                        s.send(Command::Disconnect);
                    })
                    .child(icon(&LOGOUT, 16.).color(self.muted))
                    .child(self.label("Sign out")),
                )
                .child(self.line())
                .child(self.appearance(s));
        }
        let mut form = panel
            .w(336.)
            .padding(16.)
            .gap(12.)
            .child(self.label("Server address"))
            .child(row().child(self.field(
                "url",
                "Alloy address",
                "https://alloy.example.com",
                &s.url,
                |s| &mut s.url,
                connect,
            )));
        if let Some(message) = &s.login_error {
            form = form.child(txt(message, 13., 400., self.warning).wrap());
        }
        form.child(self.button(
            "login",
            "Sign in with browser",
            ButtonStyle::Primary,
            &ARROW,
            connect,
        ))
        .child(self.line())
        .child(self.appearance(s))
    }
}
