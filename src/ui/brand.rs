//! The logo, and the printed water that stands in for a missing picture.
use super::Palette;
use super::icons::LOGO;
use rune::{El, Icon, OwnedIcon, Pixels, SurfaceFit, el, icon, row};
use std::sync::LazyLock;

/// The outlined name, and its size for a mark one point high.
static WORDMARK: LazyLock<(OwnedIcon, f32, f32)> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Token {
        view_box: String,
        width_em: f32,
        height_em: f32,
        path: String,
    }
    let token: Token = serde_json::from_str(include_str!("../../assets/wordmark.json"))
        .expect("the brand's wordmark token");
    let svg = format!(
        r#"<svg viewBox="{}"><path fill="currentColor" d="{}"/></svg>"#,
        token.view_box, token.path
    );
    // The web app sets the name at 0.72 of the mark's height.
    (
        Icon::from_restricted_svg("wordmark", &svg).expect("the brand's wordmark outline"),
        token.width_em * 0.72,
        token.height_em * 0.72,
    )
});

/// Halftone dots, drawn as an alpha mask and tinted with the text color.
struct Sheet {
    width: f32,
    height: f32,
    pitch: f32,
    /// How long the waves are.
    stretch: f32,
    /// Pixels per unit.
    scale: f32,
    /// How dark a wave between 0 and 1 prints, by its depth between 0 and 1.
    tone: fn(f32, f32) -> f32,
}

/// Fades in from an empty top, so the sign-in page keeps a clear sky.
static PAGE: LazyLock<Pixels> = LazyLock::new(|| {
    Sheet {
        width: 1600.,
        height: 900.,
        pitch: 8.,
        stretch: 170.,
        scale: 1.25,
        tone: |wave, depth| ease((depth * 1.25).min(1.)) * (0.18 + 0.7 * (wave - 0.42).max(0.)),
    }
    .print()
});

/// Wider than the pictures it fills, so each one can show another part.
const CARD: (f32, f32) = (960., 200.);
static CARDS: LazyLock<Pixels> = LazyLock::new(|| {
    Sheet {
        width: CARD.0,
        height: CARD.1,
        pitch: 4.,
        stretch: 48.,
        scale: 2.,
        tone: |wave, depth| (0.3 + 0.7 * depth) * (0.18 + 0.85 * (wave - 0.38).max(0.)),
    }
    .print()
});

fn ease(t: f32) -> f32 {
    t * t * (3. - 2. * t)
}

/// Smooth noise between 0 and 1 that is the same on every start.
fn noise(x: f32, y: f32) -> f32 {
    let grain = |column: f32, row: f32| {
        let value = (column * 127.1 + row * 311.7).sin() * 43_758.547;
        value - value.floor()
    };
    let mix = |from: f32, to: f32, amount: f32| from + (to - from) * amount;
    let (column, row) = (x.floor(), y.floor());
    let u = ease(x - column);
    mix(
        mix(grain(column, row), grain(column + 1., row), u),
        mix(grain(column, row + 1.), grain(column + 1., row + 1.), u),
        ease(y - row),
    )
}

impl Sheet {
    /// Print long, flat waves on a 45° screen. They grow taller towards the
    /// viewer. `printWaves` in the web app draws the same picture.
    fn print(&self) -> Pixels {
        let size = |length: f32| (length * self.scale) as usize;
        let (w, h) = (size(self.width), size(self.height));
        let mut rgba = vec![0; w * h * 4];
        let step = self.pitch / 2.;
        for line in 0..((self.height + self.pitch) / step) as usize {
            let y = line as f32 * step;
            let depth = y / self.height;
            let wave_row = 1.6 * y / self.pitch / (1. + 0.6 * depth);
            for n in 0..((self.width + self.pitch) / self.pitch) as usize {
                let x = (line % 2) as f32 * step + n as f32 * self.pitch;
                let tone = (self.tone)(noise(x / self.stretch, wave_row), depth);
                // Dots come in six sizes.
                let radius = (tone * 6.).round() / 6. * self.pitch * self.scale / 2.;
                if radius <= 0. {
                    continue;
                }
                let (cx, cy) = (x * self.scale, y * self.scale);
                let span = |center: f32, limit: usize| {
                    let from = (center - radius - 1.).max(0.) as usize;
                    from.min(limit)..((center + radius + 2.) as usize).min(limit)
                };
                for py in span(cy, h) {
                    for px in span(cx, w) {
                        let distance = (px as f32 + 0.5 - cx).hypot(py as f32 + 0.5 - cy);
                        let cover = (radius + 0.5 - distance).clamp(0., 1.) * 255.;
                        let pixel = (py * w + px) * 4;
                        rgba[pixel..pixel + 3].fill(255);
                        rgba[pixel + 3] = rgba[pixel + 3].max(cover as u8);
                    }
                }
            }
        }
        Pixels::from_rgba(w as u32, h as u32, rgba)
    }
}

impl Palette {
    pub(super) fn mark(&self, size: f32) -> El {
        el().role("img")
            .label("Funkbild Sync")
            .child(icon(&LOGO, size).color(self.fg))
    }

    pub(super) fn logo(&self, size: f32) -> El {
        let (name, w, h) = &*WORDMARK;
        row()
            .center_y()
            .gap(size * 0.3)
            .role("img")
            .label("Funkbild Sync")
            .child(icon(&LOGO, size).color(self.fg))
            .child(
                // An icon is square. Let the empty space above and below spill out.
                el().size(w * size, h * size)
                    .center()
                    .child(icon(name, w * size).color(self.fg)),
            )
    }

    /// Covers the page behind the sign-in card.
    pub(super) fn water(&self) -> El {
        el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .a11y_hidden()
            .pixels_fit(&PAGE, SurfaceFit::Fill)
            .pixels_tint(self.fg.alpha(0.4))
    }

    /// Fills a picture frame. The seed picks the stretch of water.
    pub(super) fn missing_picture(&self, seed: &str) -> El {
        let part = seed
            .bytes()
            .fold(0u32, |sum, b| sum.wrapping_mul(31).wrapping_add(b.into()))
            % 100;
        el().absolute(-(part as f32 / 100. * (CARD.0 - 480.)).round(), 0.)
            .size(CARD.0, CARD.1)
            .a11y_hidden()
            .pixels(&CARDS)
            .pixels_tint(self.fg.alpha(0.4))
    }
}
