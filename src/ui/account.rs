use super::Palette;
use super::icons::{ARROW, BROWSER, CLOSE, DOWN, LOCK, LOGOUT, SERVER};
use super::primitives::{ButtonStyle, flex, txt};
use crate::{Command, State, api::Access, recent::Storage, transfer::storage_size};
use rune::{ColorScheme, El, TextEdit, Tx, col, el, icon, row};

fn hostname(origin: &str) -> &str {
    origin
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/')
}

fn connect(s: &mut State, _: &mut Tx) {
    sign_in(s, Access::for_sign_in(&s.url.text, &s.lib));
}

fn sign_in(s: &mut State, access: Access) {
    if s.sign_in.is_some() {
        return;
    }
    s.sign_in = Some(crate::api::SignIn::Checking);
    s.login_error = None;
    s.error.clear();
    s.send(Command::Connect(s.url.text.clone(), access));
}

impl Palette {
    pub(super) fn reconnect(&self, compact: bool) -> El {
        self.button(
            "reconnect",
            "Sign in again",
            ButtonStyle::Primary,
            &ARROW,
            move |s, tx| {
                if !s.can_reconnect() {
                    return;
                }
                if compact {
                    s.show_full();
                }
                // Always use the host shown beside the action, even if an edit
                // to the server field was dismissed without being submitted.
                s.url = TextEdit::new(&s.lib.instance);
                s.account_open = true;
                connect(s, tx);
            },
        )
    }

    pub(super) fn reconnect_tray(&self, s: &State) -> El {
        row()
            .gap(8.)
            .center_y()
            .child(icon(&LOCK, 16.).color(self.muted))
            .child(
                self.label(hostname(&s.lib.instance))
                    .grow(1.)
                    .min_w(0.)
                    .elide_middle(),
            )
            .child(self.reconnect(true))
    }

    pub(super) fn account_button(&self, s: &State) -> El {
        let title = if s.sign_in.is_some() {
            "Signing in…"
        } else if s.connected || s.can_reconnect() {
            hostname(&s.lib.instance)
        } else {
            "Connect to Alloy"
        };
        let mut trigger = self
            .action("connection", title, |s, tx| {
                s.account_open = true;
                if s.connected
                    && let Some(monitor) = &s.monitor
                {
                    monitor.storage();
                } else if s.sign_in.is_none() && !s.connected {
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
        if s.connected || s.sign_in.is_some() {
            trigger = trigger.child(el().size(7., 7.).radius(4.).fill(if s.sign_in.is_some() {
                self.accent
            } else {
                self.success
            }));
        } else if s.can_reconnect() {
            trigger = trigger.child(icon(&LOCK, 16.).color(self.muted));
        } else {
            trigger = trigger.child(icon(&SERVER, 16.).color(self.accent));
        }
        trigger
            .child(
                txt(
                    title,
                    13.,
                    500.,
                    if s.connected || s.can_reconnect() {
                        self.fg
                    } else {
                        self.accent
                    },
                )
                .min_w(0.)
                .elide_middle(),
            )
            .child(icon(&DOWN, 14.).color(self.muted))
    }

    fn account_details(&self, s: &State) -> El {
        let (detail, fraction) = match &s.storage {
            Storage::Loading => ("Checking…".into(), None),
            Storage::Unavailable => ("Unavailable".into(), None),
            Storage::Usage(usage) => {
                let used = storage_size(usage.used_bytes);
                match usage.quota_bytes {
                    Some(quota) => (
                        format!("{used} / {}", storage_size(quota)),
                        Some((usage.used_bytes as f64 / quota.max(1) as f64).min(1.)),
                    ),
                    None => (format!("{used} used · No limit"), None),
                }
            }
        };
        let ink = match fraction {
            Some(ratio) if ratio >= 0.95 => self.danger,
            Some(ratio) if ratio >= 0.8 => self.warning,
            _ => self.accent,
        };
        // Keep the actions in place as the storage request completes.
        let mut meter = el().h(5.).w_full();
        if let Some(fraction) = fraction {
            meter = meter
                .key("quota")
                .radius(3.)
                .fill(self.border)
                .child(el().w_frac(fraction as f32).h(5.).radius(3.).fill(ink));
        }
        col()
            .px(12.)
            .py(10.)
            .gap(10.)
            .child(
                row()
                    .center_y()
                    .gap(6.)
                    .child(
                        txt(format!("@{}", s.username), 14., 600., self.fg)
                            .key("username")
                            .grow(1.)
                            .min_w(0.)
                            .truncate(),
                    )
                    .child(icon(&LOCK, 13.).color(self.muted))
                    .child(txt(
                        if s.lib.downloads.is_some() {
                            "Two-way sync"
                        } else {
                            "Drafts only"
                        },
                        12.,
                        500.,
                        self.muted,
                    )),
            )
            .child(
                col()
                    .gap(6.)
                    .child(
                        row()
                            .center_y()
                            .gap(8.)
                            .child(txt("Storage", 12., 500., self.muted))
                            .child(flex())
                            .child(
                                txt(
                                    detail,
                                    12.,
                                    500.,
                                    if fraction.is_some_and(|r| r >= 0.8) {
                                        ink
                                    } else {
                                        self.secondary
                                    },
                                )
                                .key("storage"),
                            ),
                    )
                    .child(meter),
            )
    }

    fn appearance(&self, s: &State) -> El {
        let mut choices = row()
            .role("radiogroup")
            .label("Appearance")
            .gap(3.)
            .padding(3.)
            .radius(9.)
            .border(1., self.border)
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

    pub(super) fn account_panel(&self, s: &State, onboarding: bool) -> El {
        let panel = self
            .dialog("account", "Alloy account")
            .modal(true, |s: &mut State| s.account_open = false);
        if let Some(phase) = s.sign_in {
            return panel.w(336.).padding(14.).child(
                row()
                    .key("sign-in-status")
                    .center_y()
                    .gap(10.)
                    .child(icon(&BROWSER, 23.).color(self.accent))
                    .child(
                        col()
                            .gap(4.)
                            .grow(1.)
                            .min_w(0.)
                            .child(self.label(phase.label()))
                            .child(self.hint(hostname(&s.url.text)).elide_middle()),
                    )
                    .child(
                        self.action("cancel", "Cancel sign-in", |s, _| s.send(Command::Cancel))
                            .child(self.label("Cancel")),
                    ),
            );
        }
        if s.connected {
            let url = s.lib.instance.clone();
            return panel
                .w(280.)
                .padding(5.)
                .gap(2.)
                .child(self.account_details(s))
                .child(self.line())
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
        let mut form = panel.w(336.).padding(16.).gap(12.);
        if onboarding {
            form = form.child(
                row()
                    .center_y()
                    .child(self.heading("Sign in to Alloy"))
                    .child(flex())
                    .child(self.ghost_icon(
                        "close-sign-in",
                        "Close sign-in",
                        &CLOSE,
                        16.,
                        |s, _| {
                            s.account_open = false;
                        },
                    )),
            );
        }
        form = form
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
            form = form.child(self.notice("login-error", message));
        }
        let two_way = Access::for_sign_in(&s.url.text, &s.lib) == Access::TwoWay;
        form = form.child(self.button(
            "login",
            if two_way {
                "Sign in for two-way sync"
            } else {
                "Sign in with browser"
            },
            ButtonStyle::Primary,
            &ARROW,
            connect,
        ));
        if two_way {
            form = form.child(self.button(
                "login-uploads",
                "Sign in for uploads only",
                ButtonStyle::Secondary,
                &LOCK,
                |s, _| sign_in(s, Access::Upload),
            ));
        }
        form.child(self.line()).child(self.appearance(s))
    }
}
