//! Colours. See `Resources/StyleGuide.md`: white, black and light grey, with
//! colour kept for things that mean something.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub background: Color,
    pub text: Color,
    pub muted: Color,
    /// Code blocks, table headers, the status bar.
    pub panel: Color,
    pub border: Color,
    pub link: Color,
    pub selection: Color,
    pub mark: Color,
}

pub const LIGHT: Theme = Theme {
    background: Color::rgb(0xff, 0xff, 0xff),
    text: Color::rgb(0x1a, 0x1a, 0x1a),
    muted: Color::rgb(0x8a, 0x8a, 0x90),
    panel: Color::rgb(0xf0, 0xf0, 0xf2),
    border: Color::rgb(0xdc, 0xdc, 0xe0),
    link: Color::rgb(0x25, 0x63, 0xeb),
    selection: Color::rgb(0xcf, 0xde, 0xfb),
    mark: Color::rgb(0xff, 0xf0, 0x9e),
};
