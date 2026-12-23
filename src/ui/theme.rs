//! Funkbild's colors, from `web/src/ui/styles/globals.css` in the server
//! repository. Controls are ink on paper. Red is for the logo, for a running
//! transfer, and for trouble.
use rune::{Color, ColorScheme};

#[derive(Clone, Copy)]
pub(super) struct Palette {
    /// The page.
    pub(super) background: Color,
    /// Bars and blocks that sit on the page.
    pub(super) surface: Color,
    /// Buttons, menus and dialogs.
    pub(super) raised: Color,
    pub(super) input: Color,
    pub(super) border: Color,
    pub(super) strong: Color,
    pub(super) fg: Color,
    pub(super) muted: Color,
    pub(super) faint: Color,
    pub(super) hover: Color,
    /// Filled controls use the text color, and page color on top of it.
    pub(super) ink_hover: Color,
    pub(super) on_ink: Color,
    pub(super) thumb: Color,
    /// The logo's red, for shapes.
    pub(super) signal: Color,
    /// A red that stays readable as text.
    pub(super) trouble: Color,
    pub(super) shadow: Color,
    /// Current window dimensions in logical points.
    pub(super) viewport: (f32, f32),
}

impl Palette {
    pub(super) fn new(scheme: ColorScheme, system_dark: bool, viewport: (f32, f32)) -> Self {
        let dark = match scheme {
            ColorScheme::System => system_dark,
            ColorScheme::Dark => true,
            ColorScheme::Light => false,
        };
        let pick = |night, day| Color::srgb(if dark { night } else { day });
        let fg = pick(0xf2f0e9, 0x081527);
        Self {
            background: pick(0x101115, 0xedeae2),
            surface: pick(0x18191d, 0xe8e5de),
            raised: pick(0x202125, 0xe3e1da),
            input: pick(0x2a2b2e, 0xdcdbd5),
            border: pick(0x323336, 0xcfcfcb),
            strong: pick(0x434345, 0xbcbdbb),
            fg,
            muted: pick(0xbab9b5, 0x394452),
            faint: pick(0x8e8d8c, 0x4c5562),
            hover: fg.alpha(0.07),
            ink_hover: pick(0xceccc7, 0x222e3e),
            on_ink: pick(0x101115, 0xedeae2),
            thumb: pick(0xbab9b5, 0x4c5562),
            signal: pick(0xfa4337, 0xd83128),
            trouble: pick(0xfa4337, 0xb5241b),
            shadow: Color::BLACK.alpha(if dark { 0.45 } else { 0.16 }),
            viewport,
        }
    }
}
