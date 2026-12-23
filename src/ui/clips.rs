use super::Palette;
use super::primitives::ButtonStyle;
use crate::{Stamp, State, recent};
use rune::{El, el};
use std::path::Path;
use time::{OffsetDateTime, UtcOffset, macros::format_description};

pub(super) fn clip_time(when: OffsetDateTime, now: OffsetDateTime) -> String {
    let minutes = (now - when).whole_minutes();
    match minutes {
        ..=0 => "Just now".into(),
        1..60 => format!("{minutes}m ago"),
        60..1440 => format!("{}h ago", minutes / 60),
        1440..10080 => format!("{}d ago", minutes / 1440),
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
        1_000_000..1_000_000_000 => format!("{:.0} MB", bytes as f64 / 1e6),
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

impl State {
    /// A link to a private draft only works for its owner.
    pub(super) fn shareable(&self, id: &str) -> bool {
        self.metadata.get(id).is_some_and(|m| {
            !m.unavailable
                && m.clip.as_ref().is_some_and(|clip| {
                    clip.status != recent::Status::Failed
                        && matches!(
                            clip.privacy,
                            recent::Privacy::Public | recent::Privacy::Unlisted
                        )
                })
        })
    }
}

impl Palette {
    /// Where a clip stands on Funkbild, or nothing until its details load.
    pub(super) fn clip_status(meta: Option<&recent::Metadata>) -> Option<&'static str> {
        let meta = meta?;
        if meta.unavailable {
            return Some("No longer on Funkbild");
        }
        meta.clip.as_ref().map(recent::Clip::label)
    }

    pub(super) fn copy_link(&self, s: &State, key: String, id: &str, url: String) -> El {
        let copied = s.copied.as_deref() == Some(id);
        let id = id.to_owned();
        self.button(
            key,
            if copied { "Copied" } else { "Copy link" },
            ButtonStyle::Quiet,
            move |s, tx| s.copy_link(&id, &url, tx),
        )
    }

    pub(super) fn reupload(&self, i: usize, path: &Path, id: &str) -> El {
        let path = path.to_owned();
        let id = id.to_owned();
        self.button(
            format!("reupload-{i}"),
            "Re-upload",
            ButtonStyle::Secondary,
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
    }

    /// A 16:9 frame. The caller sets its size.
    pub(super) fn picture(&self, s: &State, path: &Path, expected: Option<Stamp>) -> El {
        let frame = el().fill(self.raised);
        if let Some((stamp, image)) = s.frames.get(path)
            && expected.is_none_or(|s| s == *stamp)
        {
            frame.pixels_fit(image.pixels(), rune::SurfaceFit::Fill)
        } else {
            frame
                .clip_rounded(6.)
                .child(self.missing_picture(&path.to_string_lossy()))
        }
        .radius(6.)
        // Drawn over the picture, so dark footage keeps an edge on a dark page.
        .child(
            el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .radius(6.)
                .border(1., self.fg.alpha(0.12)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refreshed_title_and_link_follow_server_edits() {
        let path = Path::new("/gaming/Arena - 2026-12-15 15-10-44.mp4");
        let row = recent::Remote {
            id: "clip".into(),
            slug: Some("old".into()),
        };
        let origin = "https://funkbild.example";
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
            "https://funkbild.example/games/old/clips/clip"
        );
        assert_eq!(
            clip_url(origin, &row, Some(&meta)).unwrap(),
            "https://funkbild.example/games/new-game/clips/clip"
        );
        let clip = meta.clip.as_mut().unwrap();
        clip.title = "Last round".into();
        clip.game_ref = None;
        assert_eq!(recent_title(path, meta.clip.as_ref()), "Last round");
        assert_eq!(
            clip_url(origin, &row, Some(&meta)).unwrap(),
            "https://funkbild.example/games/uncategorised/clips/clip"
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
