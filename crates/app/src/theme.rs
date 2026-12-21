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

    /// Perceived brightness, from 0 to 1.
    fn brightness(self) -> f32 {
        let part = |c: u8, share: f32| (f32::from(c) / 255.0).powf(2.2) * share;
        part(self.r, 0.2126) + part(self.g, 0.7152) + part(self.b, 0.0722)
    }

    fn towards(self, other: Self, share: f32) -> Self {
        let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * share) as u8;
        Self::rgb(mix(self.r, other.r), mix(self.g, other.g), mix(self.b, other.b))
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
    /// Behind the interface element under the mouse, or switched on.
    pub active: Color,
    pub link: Color,
    pub selection: Color,
    pub mark: Color,
    /// Behind text matching a search.
    pub found: Color,
}

impl Theme {
    /// A colour chosen in the document, lightened if a dark background would
    /// make it hard to read. Colours are usually picked against white.
    pub fn readable(&self, color: Color) -> Color {
        let background = self.background.brightness();
        if background > 0.4 {
            return color;
        }
        // The contrast ratio accessibility guidelines ask of normal text.
        let enough = |c: Color| (c.brightness() + 0.05) / (background + 0.05) >= 4.5;
        let steps = (0..=20).map(|i| color.towards(self.text, i as f32 / 20.0));
        steps.into_iter().find(|c| enough(*c)).unwrap_or(self.text)
    }
}

pub const LIGHT: Theme = Theme {
    background: Color::rgb(0xff, 0xff, 0xff),
    text: Color::rgb(0x1a, 0x1a, 0x1a),
    muted: Color::rgb(0x8a, 0x8a, 0x90),
    panel: Color::rgb(0xf0, 0xf0, 0xf2),
    border: Color::rgb(0xdc, 0xdc, 0xe0),
    active: Color::rgb(0xe2, 0xe2, 0xe6),
    link: Color::rgb(0x25, 0x63, 0xeb),
    selection: Color::rgb(0xcf, 0xde, 0xfb),
    mark: Color::rgb(0xff, 0xf0, 0x9e),
    found: Color::rgb(0xfd, 0xe3, 0xb8),
};

pub const DARK: Theme = Theme {
    background: Color::rgb(0x1e, 0x1e, 0x1f),
    text: Color::rgb(0xe8, 0xe8, 0xea),
    muted: Color::rgb(0x9a, 0x9a, 0x9f),
    panel: Color::rgb(0x2a, 0x2a, 0x2c),
    border: Color::rgb(0x42, 0x42, 0x46),
    active: Color::rgb(0x3a, 0x3a, 0x3d),
    link: Color::rgb(0x5b, 0x8c, 0xf0),
    selection: Color::rgb(0x2f, 0x48, 0x78),
    mark: Color::rgb(0x6b, 0x5a, 0x14),
    found: Color::rgb(0x6a, 0x4a, 0x1c),
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_mode_keeps_chosen_colours_readable() {
        let (navy, black) = (Color::rgb(0, 0, 0x80), Color::rgb(0, 0, 0));
        assert_eq!(LIGHT.readable(navy), navy);
        let shown = DARK.readable(navy);
        assert!(shown.brightness() > 0.2 && shown.b > shown.r, "lighter, but still blue");
        assert!(DARK.readable(black).brightness() > 0.2);
        let pale = Color::rgb(0xff, 0xe0, 0x80);
        assert_eq!(DARK.readable(pale), pale);
    }
}
