use super::Palette;
use super::clips::{amount, clip_title};
use super::primitives::{flex, txt};
use crate::{State, transfer};
use rune::{El, col, el, row};

impl Palette {
    fn transfer(&self, s: &State, p: &transfer::Progress, compact: bool) -> El {
        use transfer::Phase;
        let fraction = (p.done as f64 / p.total.max(1) as f64).clamp(0., 1.) as f32;
        let detail = match p.phase {
            Phase::Preparing => amount(p.total),
            Phase::Finalizing => "Waiting for Alloy".to_owned(),
            _ => format!("{} / {}", amount(p.done), amount(p.total)),
        };
        let mut title = row().center_y().gap(8.).child(
            self.label(clip_title(&p.path))
                .grow(1.)
                .min_w(0.)
                .truncate(),
        );
        if matches!(
            p.phase,
            Phase::Checking | Phase::Uploading | Phase::Downloading(_)
        ) {
            title = title.child(txt(
                format!(
                    "{}%",
                    (fraction * 100.)
                        .round()
                        .min(if p.done < p.total { 99. } else { 100. }) as u32
                ),
                13.,
                600.,
                self.accent,
            ));
        }
        let mut info = row().center_y().gap(6.);
        if !compact {
            info = info
                .child(self.label(p.phase.label()))
                .child(self.hint("·"));
        }
        info = info
            .child(txt(detail, 12., 400., self.muted).min_w(0.).truncate())
            .child(flex());
        if p.rate.is_finite() && p.rate > 0. && p.done < p.total {
            let secs = ((p.total - p.done) as f64 / p.rate).ceil() as u64;
            let eta = if secs < 60 {
                format!("{secs}s")
            } else {
                format!("{}m {}s", secs / 60, secs % 60)
            };
            let speed = format!("{:.1} MB/s", p.rate / 1e6);
            info = info.child(txt(
                if compact {
                    speed
                } else {
                    format!("{speed} · {eta} left")
                },
                12.,
                400.,
                self.muted,
            ));
        }
        let mut details = col().min_w(0.).grow(1.).shrink_by(1.).gap(6.).child(title);
        if p.phase != Phase::Preparing {
            details = details.child(
                el().w_full()
                    .h(5.)
                    .radius(3.)
                    .fill(self.border)
                    .child(el().w_frac(fraction).h(5.).radius(3.).fill(self.accent)),
            );
        }
        row()
            .key(if matches!(p.phase, Phase::Downloading(_)) {
                "download"
            } else {
                "upload"
            })
            .px(12.)
            .center_y()
            .gap(12.)
            .child(self.thumbnail(s, &p.path, None, compact))
            .child(details.child(info))
    }

    pub(super) fn with_activity(&self, mut content: El, s: &State, compact: bool) -> El {
        if let Some(progress) = &s.progress {
            if !compact {
                content = content.child(self.line());
            }
            content = content.child(self.transfer(s, progress, compact));
        }
        // Two-way setup places the notice next to its approval controls.
        if !s.error.is_empty() && (compact || s.page != crate::Page::TwoWay) {
            content = content.child(self.notice("error", &s.error));
        }
        content
    }
}
