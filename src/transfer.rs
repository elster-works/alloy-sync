use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};

// Match the binary units Funkbild uses for account quotas.
pub fn storage_size(bytes: u64) -> String {
    let mut value = bytes as f64;
    let mut unit = "B";
    for next in ["KiB", "MiB", "GiB", "TiB", "PiB", "EiB"] {
        if value < 1024. {
            break;
        }
        value /= 1024.;
        unit = next;
    }
    if value < 10. && value.fract() != 0. {
        format!("{value:.1} {unit}")
    } else {
        format!("{value:.0} {unit}")
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Checking,
    Preparing,
    Uploading,
    Downloading(uuid::Uuid),
    Finalizing,
}
impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Checking => "Checking recording",
            Self::Preparing => "Preparing upload",
            Self::Uploading => "Uploading",
            Self::Downloading(_) => "Downloading",
            Self::Finalizing => "Finalizing",
        }
    }
}

pub struct Progress {
    pub path: PathBuf,
    pub total: u64,
    pub phase: Phase,
    pub done: u64,
    pub rate: f64,
}

pub enum Event {
    Frame(Vec<u8>),
    Update(Phase, u64, f64),
}
pub type Report = Arc<dyn Fn(Event) + Send + Sync>;

// Files may be short, missing or undecodable. The preview never gates uploading.
pub fn preview(path: &Path) -> Option<Vec<u8>> {
    frame(path, false)
}

/// Local thumbnails may use a dark gameplay frame that we wouldn't send
/// as an upload preview. The recording itself is always read-only.
pub fn thumbnail(path: &Path) -> Option<Vec<u8>> {
    frame(path, true)
}

/// Width of a local thumbnail, sharp enough for a card on a dense screen.
pub const THUMBNAIL: u32 = 512;

fn frame(path: &Path, local: bool) -> Option<Vec<u8>> {
    // Funkbild takes upload previews of up to 24 KiB.
    let (w, limit) = if local {
        (THUMBNAIL, 96 * 1024)
    } else {
        (256, 24 * 1024)
    };
    let h = w * 9 / 16;
    // Replay buffers often start on a loading screen. Try keyframes near
    // the end first, then the opening and a decoded frame for short fades.
    // Reject frames where at least 90% of pixels are nearly black.
    let base = format!(
        "trim=end_frame=8,scale={w}:{h}:force_original_aspect_ratio=increase:out_range=full,\
        crop={w}:{h},format=yuv420p,"
    );
    const NORMAL: &str = concat!(
        "blackframe=amount=0:threshold=24,",
        "metadata=mode=select:key=lavfi.blackframe.pblack:value=90:function=less"
    );
    // Dark scenes still have highlights. Require more than 1% of the
    // pixels at luma 64 or above before lifting shadows in the thumbnail.
    const DARK: &str = concat!(
        "blackframe=amount=0:threshold=64,",
        "metadata=mode=select:key=lavfi.blackframe.pblack:value=99:function=less,",
        "eq=gamma=1.6:gamma_weight=0.8"
    );
    let opening = ["-skip_frame", "nokey", "-ss", "0"];
    let attempts = [
        (["-skip_frame", "nokey", "-sseof", "-10"], NORMAL),
        (opening, NORMAL),
        (["-skip_frame", "default", "-ss", "1"], NORMAL),
    ];
    for (seek, filter) in attempts.into_iter().chain(local.then_some((opening, DARK))) {
        let mut command = Command::new("ffmpeg");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // Keep background thumbnail extraction from opening a console.
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let out = command
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-timelimit",
                "5",
                "-threads",
                "1",
                "-filter_threads",
                "1",
                "-protocol_whitelist",
                "file",
                "-f",
                "mov",
            ])
            .args(seek)
            .arg("-i")
            .arg(path)
            .args([
                "-map",
                "0:v:0",
                "-frames:v",
                "1",
                "-an",
                "-vf",
                &format!("{base}{filter}"),
                "-threads",
                "1",
                "-q:v",
                "5",
                "-f",
                "image2pipe",
                "-c:v",
                "mjpeg",
                "pipe:1",
            ])
            .output()
            .ok()?;
        if out.status.success()
            && out.stdout.starts_with(&[0xff, 0xd8])
            && out.stdout.len() <= limit
        {
            return Some(out.stdout);
        }
    }
    None
}

// reqwest pulls from the reader as the network accepts data. Only acknowledged
// parts are written to the resumable checkpoint, regardless of bytes read here.
pub struct Part<R> {
    input: R,
    sent: u64,
    initial: u64,
    start: Instant,
    last: Instant,
    report: Report,
}
impl<R: Read> Part<R> {
    pub fn new(input: R, sent: u64, initial: u64, start: Instant, report: Report) -> Self {
        Self {
            input,
            sent,
            initial,
            start,
            last: Instant::now(),
            report,
        }
    }
}
impl<R: Read> Read for Part<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.input.read(buf)?;
        self.sent += n as u64;
        if self.last.elapsed() >= Duration::from_millis(250) {
            self.last = Instant::now();
            let rate = (self.sent - self.initial) as f64 / self.start.elapsed().as_secs_f64();
            (self.report)(Event::Update(Phase::Uploading, self.sent, rate));
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn previews_skip_black_lead_ins_and_only_local_thumbnails_recover_dark_gameplay() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.mp4");
        for (src, upload, local) in [
            ("color=black:s=128x72:r=5:d=4", false, false),
            ("color=0x101010:s=128x72:r=5:d=4", false, false),
            (
                "color=black:s=128x72:r=5:d=4,drawbox=x=30:y=30:w=20:h=16:color=white:t=fill",
                false,
                true,
            ),
            (
                "color=black:s=128x72:r=5:d=4,drawbox=color=white:t=fill:enable=gte(t\\,2)",
                true,
                true,
            ),
        ] {
            let encoded = Command::new("ffmpeg")
                .args([
                    "-nostdin",
                    "-v",
                    "error",
                    "-y",
                    "-filter_threads",
                    "1",
                    "-f",
                    "lavfi",
                    "-i",
                    src,
                    "-threads",
                    "1",
                    "-c:v",
                    "mpeg4",
                    "-g",
                    "5",
                ])
                .arg(&file)
                .status();
            if encoded
                .as_ref()
                .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
            {
                return;
            }
            assert!(encoded.unwrap().success());
            let preview = preview(&file);
            let thumb = thumbnail(&file);
            assert_eq!(preview.is_some(), upload, "{src}");
            assert_eq!(thumb.is_some(), local, "{src}");
            assert!(preview.is_none_or(|jpeg| jpeg.len() <= 24 * 1024));
        }
    }

    #[test]
    fn in_flight_progress_excludes_resumed_bytes_from_speed() {
        let (tx, rx) = std::sync::mpsc::channel();
        let start = Instant::now() - Duration::from_secs(2);
        let mut part = Part::new(
            &b"data"[..],
            100,
            100,
            start,
            Arc::new(move |e| tx.send(e).unwrap()),
        );
        part.last = start;
        let mut data = [0; 2];
        part.read_exact(&mut data).unwrap();
        assert_eq!(&data, b"da");
        let Event::Update(Phase::Uploading, 102, rate) = rx.try_recv().unwrap() else {
            panic!("missing partial progress")
        };
        assert!(rate > 0. && rate <= 1.);
    }
}
