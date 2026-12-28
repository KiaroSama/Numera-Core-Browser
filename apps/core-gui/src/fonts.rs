//! Embedded GoLogin 4.61.0 font stack: Roboto (Apache-2.0) + JetBrains Mono (SIL OFL 1.1).

use iced::{Font, font::Weight};

pub const ROBOTO_LIGHT_BYTES: &[u8] = include_bytes!("../../../assets/fonts/Roboto-Light.ttf");
pub const ROBOTO_REGULAR_BYTES: &[u8] = include_bytes!("../../../assets/fonts/Roboto-Regular.ttf");
pub const ROBOTO_MEDIUM_BYTES: &[u8] = include_bytes!("../../../assets/fonts/Roboto-Medium.ttf");
pub const ROBOTO_BOLD_BYTES: &[u8] = include_bytes!("../../../assets/fonts/Roboto-Bold.ttf");

pub const JETBRAINS_MONO_REGULAR_BYTES: &[u8] =
    include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf");
pub const JETBRAINS_MONO_MEDIUM_BYTES: &[u8] =
    include_bytes!("../../../assets/fonts/JetBrainsMono-Medium.ttf");

/// Every embedded font blob registered at startup so offline hosts match GoLogin typography.
pub const ALL_FONT_BYTES: &[&[u8]] = &[
    ROBOTO_LIGHT_BYTES,
    ROBOTO_REGULAR_BYTES,
    ROBOTO_MEDIUM_BYTES,
    ROBOTO_BOLD_BYTES,
    JETBRAINS_MONO_REGULAR_BYTES,
    JETBRAINS_MONO_MEDIUM_BYTES,
];

pub const FONT_UI_LIGHT: Font = Font {
    family: iced::font::Family::Name("Roboto"),
    weight: Weight::Light,
    ..Font::DEFAULT
};

pub const FONT_UI: Font = Font {
    family: iced::font::Family::Name("Roboto"),
    weight: Weight::Normal,
    ..Font::DEFAULT
};

pub const FONT_UI_MEDIUM: Font = Font {
    family: iced::font::Family::Name("Roboto"),
    weight: Weight::Medium,
    ..Font::DEFAULT
};

pub const FONT_UI_SEMIBOLD: Font = Font {
    family: iced::font::Family::Name("Roboto"),
    weight: Weight::Bold,
    ..Font::DEFAULT
};

pub const FONT_UI_BOLD: Font = Font {
    family: iced::font::Family::Name("Roboto"),
    weight: Weight::Bold,
    ..Font::DEFAULT
};

pub const FONT_DISPLAY: Font = Font {
    family: iced::font::Family::Name("Roboto"),
    weight: Weight::Bold,
    ..Font::DEFAULT
};

pub const FONT_DISPLAY_MEDIUM: Font = Font {
    family: iced::font::Family::Name("Roboto"),
    weight: Weight::Medium,
    ..Font::DEFAULT
};

pub const FONT_MONO: Font = Font {
    family: iced::font::Family::Name("JetBrains Mono"),
    weight: Weight::Normal,
    ..Font::DEFAULT
};

pub const FONT_MONO_MEDIUM: Font = Font {
    family: iced::font::Family::Name("JetBrains Mono"),
    weight: Weight::Medium,
    ..Font::DEFAULT
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_fonts_are_nonempty_truetype_binaries() {
        assert_eq!(ALL_FONT_BYTES.len(), 6);
        for bytes in ALL_FONT_BYTES {
            assert!(bytes.len() > 64_000, "font blob unexpectedly small");
            let sig = &bytes[..4];
            assert!(
                sig == [0x00, 0x01, 0x00, 0x00] || sig == b"OTTO",
                "expected TTF/OTF signature"
            );
        }
        assert_eq!(FONT_UI_LIGHT.weight, Weight::Light);
        assert_eq!(FONT_UI.weight, Weight::Normal);
        assert_eq!(FONT_DISPLAY.weight, Weight::Bold);
        assert_eq!(FONT_MONO_MEDIUM.weight, Weight::Medium);
    }
}
