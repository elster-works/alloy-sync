//! The bar under every view works like Funkbild's player: a red line along the
//! top edge for the running transfer, and one round button for sync itself.
use super::account::hostname;
use super::clips::{amount, clip_title};
use super::icons::{PAUSE, PLAY};
use super::primitives::{ButtonStyle, txt};
use super::{COLUMN, Palette};
use crate::{
    Command, State,
    transfer::{Phase, Progress},
};
use rune::{El, col, el, icon, row};

/// What the bar says when nothing is moving.
fn status(s: &State, compact: bool) -> Option<(String, String)> {
    let host = || hostname(&s.lib.instance).to_owned();
    let (title, detail) = if let Some(phase) = s.sign_in {
        // The account dialog already shows this step and its Cancel button.
        if s.account_open && !compact {
            ("Signing in", String::new())
        } else {
            (phase.label(), hostname(&s.url.text).to_owned())
        }
    } else if s.can_reconnect() {
        ("Signed out", host())
    } else if !s.connected && s.lib.signed_in {
        ("Connecting", host())
    } else if !s.connected {
        ("Not signed in", "Sign in to upload clips".into())
    } else if !s.lib.has_folders() {
        // The empty Folders view already asks for one.
        if !compact {
            return None;
        }
        ("No folders yet", "Choose where you record".into())
    } else if !s.lib.has_active_folder() {
        ("Every folder is paused", "Resume one to sync again".into())
    } else if !s.lib.running {
        (
            "Sync is paused",
            "New recordings wait until you resume".into(),
        )
    } else {
        let watching = s.folders.keys().any(|dir| s.lib.active(dir));
        (
            "Sync is on",
            match (watching, s.lib.downloads.is_some()) {
                (true, true) => "Watching for recordings and new clips",
                (true, false) => "Watching for new recordings",
                (false, true) => "Watching Funkbild for new clips",
                (false, false) => "No folder is set to upload",
            }
            .into(),
        )
    };
    Some((title.to_owned(), detail))
}

fn time_left(p: &Progress) -> Option<String> {
    if !p.rate.is_finite() || p.rate <= 0. || p.done >= p.total {
        return None;
    }
    let secs = ((p.total - p.done) as f64 / p.rate).ceil() as u64;
    Some(match secs {
        0..60 => format!("{secs}s left"),
        60..3600 => format!("{}m {}s left", secs / 60, secs % 60),
        _ => format!("{}h {}m left", secs / 3600, secs / 60 % 60),
    })
}

fn fraction(p: &Progress) -> f32 {
    (p.done as f64 / p.total.max(1) as f64).clamp(0., 1.) as f32
}

impl Palette {
    pub(super) fn bar(&self, s: &State, compact: bool) -> Option<El> {
        let progress = s.progress.as_ref().filter(|_| s.sign_in.is_none());
        let mut line = row()
            .w_full()
            .max_w(COLUMN)
            .h(if compact { 68. } else { 76. })
            .px(if compact { 16. } else { self.margin() })
            .center_y()
            .gap(if compact || self.viewport.0 < 460. {
                10.
            } else {
                14.
            });
        if s.connected && s.sign_in.is_none() && s.lib.has_active_folder() {
            line = line.child(self.play_button(s));
        }
        let line = match progress {
            Some(p) => self.transfer(line, s, p, compact),
            None => {
                let (title, detail) = status(s, compact)?;
                self.standby(line, s, &title, &detail, compact)
            }
        };
        let mut bar = col()
            .key("bar")
            .w_full()
            .items_center()
            .fill(self.surface)
            .child(line);
        let edge = el().pin(Some(0.), Some(0.), Some(0.), None);
        bar = bar.child(edge.h(1.).fill(self.border));
        if let Some(p) = progress {
            let done = match p.phase {
                Phase::Preparing => 0.,
                Phase::Finalizing => 1.,
                _ => fraction(p),
            };
            bar = bar.child(
                el().pin(Some(0.), Some(0.), Some(0.), None)
                    .h(3.)
                    .fill(self.border)
                    .role("progressbar")
                    .label(p.phase.label())
                    .range_value(done.into(), 0., 1.)
                    .child(el().w_frac(done).h(3.).fill(self.signal)),
            );
        }
        Some(bar)
    }

    fn play_button(&self, s: &State) -> El {
        let (title, glyph, ink) = if s.lib.running {
            ("Pause sync", &PAUSE, self.fg)
        } else {
            ("Resume sync", &PLAY, self.on_ink)
        };
        let button = self
            .action("control", title, State::toggle)
            .help(title)
            .center()
            .px(0.)
            .size(40., 40.)
            .radius(20.);
        if s.lib.running {
            button.fill(self.raised).border(1., self.strong)
        } else {
            button.fill(self.fg).hover_fill(self.ink_hover)
        }
        .child(icon(glyph, 16.).color(ink))
    }

    fn standby(&self, line: El, s: &State, title: &str, detail: &str, compact: bool) -> El {
        let mut words = col()
            .grow(1.)
            .min_w(0.)
            .gap(3.)
            .child(txt(title, 14., 600., self.fg).truncate());
        if !detail.is_empty() {
            words = words.child(self.small(detail).truncate());
        }
        let line = line.child(words);
        if s.sign_in.is_some() {
            if s.account_open && !compact {
                return line;
            }
            line.child(
                self.button("cancel-access", "Cancel", ButtonStyle::Secondary, |s, _| {
                    s.send(Command::Cancel)
                }),
            )
        } else if s.can_reconnect() {
            // Signing in takes over the open account dialog.
            if s.account_open {
                return line;
            }
            line.child(self.reconnect(compact))
        } else if s.connected && s.lib.has_active_folder() || !s.connected && s.lib.signed_in {
            line
        } else if compact || !s.connected {
            let action = if !s.connected {
                "Sign in"
            } else if s.lib.has_folders() {
                "Open folders"
            } else {
                "Choose folders"
            };
            line.child(self.button("control", action, ButtonStyle::Primary, State::toggle))
        } else {
            line
        }
    }

    fn transfer(&self, line: El, s: &State, p: &Progress, compact: bool) -> El {
        let (what, moving) = match p.phase {
            Phase::Checking => ("Checking", true),
            Phase::Preparing => ("Preparing upload", false),
            Phase::Uploading => ("Uploading", true),
            Phase::Downloading(_) => ("Downloading", true),
            Phase::Finalizing => ("Waiting for Funkbild", false),
        };
        let detail = if moving {
            format!("{what} {} of {}", amount(p.done), amount(p.total))
        } else {
            what.to_owned()
        };
        let mut line = line.key(if matches!(p.phase, Phase::Downloading(_)) {
            "download"
        } else {
            "upload"
        });
        if !compact && self.viewport.0 >= 540. {
            line = line.child(self.picture(s, &p.path, None).size(80., 45.).radius(4.));
        }
        line = line.child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(3.)
                .child(txt(clip_title(&p.path), 14., 600., self.fg).truncate())
                .child(txt(detail, 12., 400., self.faint).truncate()),
        );
        if !moving {
            return line;
        }
        // Reach 100% only once every byte has gone.
        let limit = if p.done < p.total { 99. } else { 100. };
        let percent = (fraction(p) * 100.).round().min(limit) as u32;
        let mut numbers =
            col()
                .items_end()
                .gap(3.)
                .child(txt(format!("{percent}%"), 14., 600., self.fg));
        if let Some(left) = time_left(p) {
            numbers = numbers.child(txt(
                if compact || self.viewport.0 < 500. {
                    left
                } else {
                    format!("{left} at {:.1} MB/s", p.rate / 1e6)
                },
                12.,
                400.,
                self.faint,
            ));
        }
        line.child(numbers)
    }
}
