use super::Palette;
use super::icons::{CLIP, UPLOAD};
use super::primitives::{ButtonStyle, SLOT, txt};
use crate::{Stamp, State, recent};
use rune::{Color, El, el, icon, row};
use std::path::Path;
use time::{OffsetDateTime, UtcOffset, macros::format_description};

pub(super) fn clip_time(when: OffsetDateTime, now: OffsetDateTime, compact: bool) -> String {
    let minutes = (now - when).whole_minutes();
    let ago = if compact { "" } else { " ago" };
    match minutes {
        ..=0 => "Just now".into(),
        1..60 => format!("{minutes}m{ago}"),
        60..1440 => format!("{}h{ago}", minutes / 60),
        1440..10080 => format!("{}d{ago}", minutes / 1440),
        _ => {
            // Use the offset on the clip's date, including daylight saving.
            let local = UtcOffset::local_offset_at(when)
                .ok()
                .and_then(|offset| when.checked_to_offset(offset))
                .unwrap_or(when);
            local
                .format(format_description!(
                    "[month repr:short] [day padding:none], [year]"
                ))
                .unwrap_or_else(|_| local.date().to_string())
        }
    }
}

pub(super) fn clip_title(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    if let Some((title, stamp)) = stem.rsplit_once(" - ")
        && !title.is_empty()
        && stamp.len() == 19
        && stamp.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 | 13 | 16 => b == b'-',
            10 => b == b' ',
            _ => b.is_ascii_digit(),
        })
    {
        return title.to_owned();
    }
    stem.into_owned()
}

pub(super) fn amount(bytes: u64) -> String {
    match bytes {
        0 => "0 MB".into(),
        1..1_000_000 => format!("{} KB", bytes.div_ceil(1000)),
        1_000_000..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.2} GB", bytes as f64 / 1e9),
    }
}

pub(super) fn edited_title<'a>(path: &Path, clip: Option<&'a recent::Clip>) -> Option<&'a str> {
    let title = clip?.title.as_str();
    (!title.trim().is_empty() && path.file_stem() != Some(title.as_ref())).then_some(title)
}

// Shorten automatic recorder titles only. Keep an owner's edits verbatim.
pub(super) fn recent_title(path: &Path, clip: Option<&recent::Clip>) -> String {
    edited_title(path, clip)
        .map(str::to_owned)
        .unwrap_or_else(|| clip_title(path))
}

pub(super) fn clip_url(
    origin: &str,
    row: &recent::Remote,
    meta: Option<&recent::Metadata>,
) -> Option<String> {
    if meta.is_some_and(|m| m.unavailable) {
        return None;
    }
    let slug = match meta.and_then(|m| m.clip.as_ref()) {
        Some(clip) => clip.game_ref.as_ref().map(|g| g.slug.as_str()),
        None => row.slug.as_deref(),
    };
    let mut url = reqwest::Url::parse(origin).ok()?;
    url.path_segments_mut().ok()?.clear().extend([
        "games",
        slug.unwrap_or("uncategorised"),
        "clips",
        &row.id,
    ]);
    Some(url.into())
}

impl Palette {
    /// Let the game or failure reason truncate before the status and date.
    pub(super) fn clip_detail(&self, title: &str, subtitle: &str) -> El {
        let mut detail = row().min_w(0.).center_y();
        let marks = ['™', '®', '©'];
        if !subtitle.is_empty()
            && !subtitle
                .trim_end_matches(marks)
                .eq_ignore_ascii_case(title.trim_end_matches(marks))
        {
            detail = detail
                .child(txt(subtitle, 12., 400., self.muted).min_w(0.).truncate())
                .child(txt(" · ", 12., 400., self.muted));
        }
        detail
    }

    pub(super) fn clip_status(&self, meta: Option<&recent::Metadata>) -> (&'static str, Color) {
        let clip = meta.and_then(|m| m.clip.as_ref());
        match clip {
            _ if meta.is_some_and(|m| m.unavailable) => ("Unavailable on Alloy", self.muted),
            Some(c) if c.status == recent::Status::Failed => (c.label(), self.danger),
            Some(c) if c.processing() => (c.label(), self.accent),
            Some(c) => (c.label(), self.muted),
            None => ("Synced", self.muted),
        }
    }

    pub(super) fn reupload(&self, i: usize, path: &Path, id: &str) -> El {
        let path = path.to_owned();
        let id = id.to_owned();
        self.button(
            &format!("reupload-{i}"),
            "Re-upload",
            ButtonStyle::Secondary,
            &UPLOAD,
            move |s, _| {
                if s.connected
                    && s.metadata.get(&id).is_some_and(|m| m.unavailable)
                    && !s.reuploads.contains(&id)
                {
                    if let Some(worker) = &s.worker {
                        worker.reupload(path.clone(), id.clone());
                    }
                    s.reuploads.insert(id.clone());
                }
            },
        )
        .w(SLOT)
    }

    pub(super) fn thumbnail(
        &self,
        s: &State,
        path: &Path,
        expected: Option<Stamp>,
        compact: bool,
    ) -> El {
        let w = if compact { 72. } else { 104. };
        let frame = el()
            .size(w, w * 9. / 16.)
            .radius(6.)
            .fill(self.accent.alpha(0.1))
            .center();
        if let Some((stamp, image)) = s.frames.get(path)
            && expected.is_none_or(|s| s == *stamp)
        {
            frame.pixels_fit(image.pixels(), rune::SurfaceFit::Fill)
        } else {
            frame.child(icon(&CLIP, 20.).color(self.accent))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refreshed_title_and_link_follow_alloy_edits() {
        let path = Path::new("/gaming/Arena - 2026-12-15 15-10-44.mp4");
        let row = recent::Remote {
            id: "clip".into(),
            slug: Some("old".into()),
        };
        let origin = "https://alloy.example";
        let mut meta = recent::Metadata {
            clip: Some(
                serde_json::from_value(serde_json::json!({
                    "title":"Arena - 2026-12-15 15-10-44","status":"ready","privacy":"private",
                    "gameRef":{"name":"New game","slug":"new-game"}
                }))
                .unwrap(),
            ),
            unavailable: false,
        };
        assert_eq!(recent_title(path, meta.clip.as_ref()), "Arena");
        assert_eq!(
            clip_url(origin, &row, None).unwrap(),
            "https://alloy.example/games/old/clips/clip"
        );
        assert_eq!(
            clip_url(origin, &row, Some(&meta)).unwrap(),
            "https://alloy.example/games/new-game/clips/clip"
        );
        let clip = meta.clip.as_mut().unwrap();
        clip.title = "Last round".into();
        clip.game_ref = None;
        assert_eq!(recent_title(path, meta.clip.as_ref()), "Last round");
        assert_eq!(
            clip_url(origin, &row, Some(&meta)).unwrap(),
            "https://alloy.example/games/uncategorised/clips/clip"
        );
        meta.unavailable = true;
        assert!(clip_url(origin, &row, Some(&meta)).is_none());
    }

    #[test]
    fn short_titles_only_drop_recorder_timestamps() {
        assert_eq!(
            clip_title(Path::new("CONTROL Resonant - 2026-12-15 15-10-44.mp4")),
            "CONTROL Resonant"
        );
        assert_eq!(
            clip_title(Path::new("Game - boss fight.v2.mp4")),
            "Game - boss fight.v2"
        );
    }
}
