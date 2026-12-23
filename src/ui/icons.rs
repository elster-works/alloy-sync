use rune::Icon;

pub(super) static LOGO: Icon = Icon::svg("funkbild", include_str!("../../assets/logo.svg"));

macro_rules! glyph {
    ($id:ident, $path:literal) => {
        pub(super) static $id: Icon = Icon {
            name: stringify!($id),
            view: 24.,
            body: concat!(
                r#"<path fill="none" stroke="currentColor" stroke-width="2" "#,
                r#"stroke-linecap="round" stroke-linejoin="round" d=""#,
                $path,
                r#""/>"#,
            ),
        };
    };
}

macro_rules! solid {
    ($id:ident, $path:literal) => {
        pub(super) static $id: Icon = Icon {
            name: stringify!($id),
            view: 24.,
            body: concat!(
                r#"<path fill="currentColor" stroke="currentColor" stroke-width="2" "#,
                r#"stroke-linejoin="round" d=""#,
                $path,
                r#""/>"#,
            ),
        };
    };
}

glyph!(EXPAND, "M14 4H20V10M20 4L13 11M10 20H4V14M4 20L11 13");
glyph!(CLOSE, "M6 6L18 18M18 6L6 18");
glyph!(LEFT, "M15 5L8 12L15 19");
glyph!(RIGHT, "M9 5L16 12L9 19");
glyph!(DOWN, "M6 9L12 15L18 9");
glyph!(ARROW, "M7 17L17 7M8 7H17V16");
glyph!(
    LINK,
    "M10 14A4 4 0 0 0 15.7 14L19 10.7A4 4 0 0 0 13.3 5L12 6.3M14 10A4 4 0 0 0 8.3 10L5 13.3A4 4 0 0 0 10.7 19L12 17.7"
);
glyph!(CHECK, "M5 12.5L10 17.5L19 7");
glyph!(ALERT, "M12 4L21 20H3ZM12 10V14M12 17H12.1");
glyph!(SEARCH, "M11 4A7 7 0 1 1 11 18A7 7 0 1 1 11 4M16 16L21 21");
solid!(PAUSE, "M7 5H9V19H7ZM15 5H17V19H15Z");
solid!(PLAY, "M7 5L19 12L7 19Z");
