use rune::{Color, ColorScheme, oklch};

fn gray(l: f32) -> Color {
    oklch(l, 0.008, 285.)
}

pub(super) struct Palette {
    pub(super) background: Color,
    pub(super) surface: Color,
    pub(super) popup: Color,
    pub(super) input: Color,
    pub(super) button: Color,
    pub(super) border: Color,
    pub(super) strong: Color,
    pub(super) hover: Color,
    pub(super) fg: Color,
    pub(super) secondary: Color,
    pub(super) muted: Color,
    pub(super) accent: Color,
    pub(super) accent_hover: Color,
    pub(super) on_accent: Color,
    pub(super) track: Color,
    pub(super) paused: Color,
    pub(super) shadow: Color,
    pub(super) success: Color,
    pub(super) danger: Color,
    pub(super) warning: Color,
}

impl Palette {
    pub(super) fn new(scheme: ColorScheme, system_dark: bool) -> Self {
        let dark = match scheme {
            ColorScheme::System => system_dark,
            ColorScheme::Dark => true,
            ColorScheme::Light => false,
        };
        let pick = |night, day| if dark { night } else { day };
        Self {
            background: pick(gray(0.135), oklch(0.99, 0.002, 285.)),
            surface: pick(gray(0.16), oklch(0.975, 0.003, 285.)),
            popup: pick(gray(0.20), Color::WHITE),
            input: pick(gray(0.20), gray(0.96)),
            button: pick(gray(0.25), gray(0.93)),
            border: pick(gray(0.27), gray(0.90)),
            strong: pick(gray(0.32), gray(0.84)),
            hover: pick(gray(0.29), gray(0.90)),
            fg: pick(gray(0.96), gray(0.20)),
            secondary: pick(gray(0.81), gray(0.4)),
            muted: pick(gray(0.74), gray(0.49)),
            accent: pick(oklch(0.76, 0.13, 293.), oklch(0.5, 0.17, 290.)),
            accent_hover: pick(oklch(0.82, 0.11, 293.), oklch(0.44, 0.16, 290.)),
            on_accent: pick(gray(0.14), Color::WHITE),
            track: pick(gray(0.36), gray(0.7)),
            paused: pick(gray(0.62), gray(0.55)),
            shadow: pick(gray(0.).alpha(0.42), gray(0.).alpha(0.14)),
            success: pick(oklch(0.8, 0.14, 155.), oklch(0.56, 0.15, 155.)),
            danger: pick(oklch(0.76, 0.15, 24.), oklch(0.48, 0.18, 24.)),
            warning: pick(oklch(0.82, 0.11, 50.), oklch(0.48, 0.13, 50.)),
        }
    }
}
