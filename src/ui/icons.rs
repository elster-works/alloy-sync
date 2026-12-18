use rune::Icon;

pub(super) static LOGO: Icon = Icon::svg("alloy", include_str!("../../assets/logo.svg"));

macro_rules! glyph {
    ($id:ident, $path:literal) => {
        pub(super) static $id: Icon = Icon {
            name: stringify!($id),
            view: 24.,
            body: concat!(
                r#"<path fill="none" stroke="currentColor" stroke-width="1.8" "#,
                r#"stroke-linecap="round" stroke-linejoin="round" d=""#,
                $path,
                r#""/>"#,
            ),
        };
    };
}

glyph!(
    FOLDER,
    "M2 7V5Q2 3 4 3H9L12 6H20Q22 6 22 8V18Q22 20 20 20H4Q2 20 2 18ZM2 9H22"
);
glyph!(HISTORY, "M3 11A9 9 0 1 1 5 18M3 5V11H9M12 7V12L16 14");
glyph!(
    SERVER,
    "M4 3H20Q22 3 22 5V9Q22 11 20 11H4Q2 11 2 9V5Q2 3 4 3ZM4 14H20Q22 14 22 16V19Q22 21 20 21H4Q2 21 2 19V16Q2 14 4 14ZM6 7H7M6 17.5H7"
);
glyph!(EXPAND, "M3 9V3H9M15 3H21V9M21 15V21H15M9 21H3V15");
glyph!(CLOSE, "M5 5L19 19M19 5L5 19");
glyph!(
    LOCK,
    "M7 10V7A5 5 0 0 1 17 7V10M6 10H18Q20 10 20 12V19Q20 21 18 21H6Q4 21 4 19V12Q4 10 6 10M12 14V17"
);
glyph!(
    LOGOUT,
    "M10 4H5Q3 4 3 6V18Q3 20 5 20H10M9 12H21M16 7L21 12L16 17"
);
glyph!(
    BROWSER,
    "M4 4H20Q22 4 22 6V18Q22 20 20 20H4Q2 20 2 18V6Q2 4 4 4ZM2 9H22M6 6.5H6.1M9 6.5H9.1M10 14L12 16L16 12"
);
glyph!(
    CLIP,
    "M4 4H20Q22 4 22 6V18Q22 20 20 20H4Q2 20 2 18V6Q2 4 4 4ZM10 9L15 12L10 15Z"
);
glyph!(LEFT, "M15 5L8 12L15 19");
glyph!(RIGHT, "M9 5L16 12L9 19");
glyph!(UPLOAD, "M12 16V3M6 9L12 3L18 9M4 15V20H20V15");
glyph!(DOWNLOAD, "M12 3V16M6 10L12 16L18 10M4 15V20H20V15");
glyph!(SYNC, "M4 8H20L15 3M20 16H4L9 21");
glyph!(PLUS, "M5 12H19M12 5V19");
glyph!(ARROW, "M5 19L19 5M6 5H19V18");
glyph!(DOWN, "M6 9L12 15L18 9");
glyph!(
    TRASH,
    "M3 6H21M9 6V3H15V6M5 6L6 21H18L19 6M10 10V17M14 10V17"
);
glyph!(PAUSE, "M8 5V19M16 5V19");
glyph!(PLAY, "M6 4L19 12L6 20Z");
glyph!(ALERT, "M12 4L21 20H3ZM12 10V14M12 17H12.1");
glyph!(SEARCH, "M11 4A7 7 0 1 1 11 18A7 7 0 1 1 11 4M16 16L21 21");
