//! Icons, as outlines on a 24 by 24 grid in SVG path notation.

pub const BOLD: &str = "M7 4h7a4 4 0 0 1 0 8H7zM7 12h8a4 4 0 0 1 0 8H7z";
pub const ITALIC: &str = "M10 4h9M5 20h9M14.5 4l-5 16";
pub const STRIKE: &str = "M17 7.5C16.5 5.5 14.7 4 12 4C6.5 4 5.5 9.5 9.5 11.5M4 12h16\
    M15 12.5C18.5 15 17 20 12 20C9 20 7 18.5 6.5 16.5";
pub const TEXT: &str = "M6 16l6-13 6 13M8.2 11.5h7.6M5 21h14";

pub const HEADING: &str = "M6 5v14M18 5v14M6 12h12";
pub const HEADINGS: [&str; 6] = [
    "M3 6v12M11.5 6v12M3 12h8.5M17 12.5l3-2v7.5",
    "M3 6v12M11.5 6v12M3 12h8.5M16 12.7a2.3 2.3 0 0 1 4.6 0c0 2-4.6 3-4.6 5.3h5",
    "M3 6v12M11.5 6v12M3 12h8.5M16 10.5h4.5l-2.7 3a2.3 2.3 0 1 1-2 3.7",
    "M3 6v12M11.5 6v12M3 12h8.5M20 18v-7.5l-4.2 5.3h5.7",
    "M3 6v12M11.5 6v12M3 12h8.5M20.7 10.5h-4l-.4 3.3a2.4 2.4 0 1 1-.3 3.5",
    "M3 6v12M11.5 6v12M3 12h8.5M20 10.5c-2.5 1-4.2 3-4.2 5.2a2.4 2.4 0 1 0 1-1.9",
];

pub const BULLETS: &str = "M4 6h.01M4 12h.01M4 18h.01M9 6h12M9 12h12M9 18h12";
pub const NUMBERS: &str = "M10 6h11M10 12h11M10 18h11M3.5 4.5l2-1.2v6\
    M3.3 15.5a1.6 1.6 0 0 1 3.2 0c0 1.5-3.2 2.7-3.2 4.7h3.5";
pub const TASKS: &str = "M3 6l1.8 1.8L8.3 4.2M3 17l1.8 1.8 3.5-3.6M12.5 6H21M12.5 12H21M12.5 18H21";

pub const QUOTE: &str = "M9.5 12h-5a1 1 0 0 1-1-1V5.5a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1V14c0 3-1.7 5-4.5 5\
    M20.5 12h-5a1 1 0 0 1-1-1V5.5a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1V14c0 3-1.7 5-4.5 5";
pub const CODE: &str = "M8.5 6.5L3 12l5.5 5.5M15.5 6.5L21 12l-5.5 5.5";
pub const DIVIDER: &str = "M5 12h14";

pub const LINK: &str = "M10 7.5l2-2a4.5 4.5 0 0 1 6.5 6.5l-2 2M14 16.5l-2 2a4.5 4.5 0 0 1-6.5-6.5l2-2\
    M9.5 14.5l5-5";
pub const COMMENT: &str = "M5 4h14a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-7l-5 4v-4H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM8 9h8M8 12.5h5";
pub const PICTURE: &str = "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z\
    M10.8 9a1.8 1.8 0 1 1-3.6 0a1.8 1.8 0 1 1 3.6 0zM21 15.5l-4.5-4.5L6.5 21";
pub const TABLE: &str =
    "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM12 3v18M3 9h18M3 15h18";
pub const ROWS: &str =
    "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM3 9h18M3 15h18";
pub const COLUMNS: &str =
    "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM9 3v18M15 3v18";
pub const INSERT: &str = "M12 5v14M5 12h14";

pub const COLOUR: &str = "M12 3.5C9.5 7.5 6 11 6 14.5a6 6 0 0 0 12 0C18 11 14.5 7.5 12 3.5z";
pub const HIGHLIGHT: &str = "M14.5 3.5l6 6-9 9h-6v-6zM11 7l6 6M4 22h16";
pub const SPACING: &str = "M6 4v16M3 7l3-3 3 3M3 17l3 3 3-3M13 6h8M13 12h8M13 18h8";

pub const ARROW: &str = "M8 10l4 4 4-4";
