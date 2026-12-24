//! Embedded SIL OFL 1.1 static fonts matching Numera Browser's Inter / Space Grotesk / JetBrains Mono pairing.

use iced::{Font, font::Weight};

pub const INTER_REGULAR_BYTES: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
pub const INTER_MEDIUM_BYTES: &[u8] = include_bytes!("../../../assets/fonts/Inter-Medium.ttf");
pub const INTER_SEMIBOLD_BYTES: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf");
pub const INTER_BOLD_BYTES: &[u8] = include_bytes!("../../../assets/fonts/Inter-Bold.ttf");

pub const SPACE_GROTESK_MEDIUM_BYTES: &[u8] =
    include_bytes!("../../../assets/fonts/SpaceGrotesk-Medium.ttf");
pub const SPACE_GROTESK_BOLD_BYTES: &[u8] =
    include_bytes!("../../../assets/fonts/SpaceGrotesk-Bold.ttf");

pub const JETBRAINS_MONO_REGULAR_BYTES: &[u8] =
    include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf");
pub const JETBRAINS_MONO_MEDIUM_BYTES: &[u8] =
    include_bytes!("../../../assets/fonts/JetBrainsMono-Medium.ttf");

/// Every embedded font blob registered at startup so offline hosts render crisply.
pub const ALL_FONT_BYTES: &[&[u8]] = &[
    INTER_REGULAR_BYTES,
    INTER_MEDIUM_BYTES,
    INTER_SEMIBOLD_BYTES,
    INTER_BOLD_BYTES,
    SPACE_GROTESK_MEDIUM_BYTES,
    SPACE_GROTESK_BOLD_BYTES,
    JETBRAINS_MONO_REGULAR_BYTES,
    JETBRAINS_MONO_MEDIUM_BYTES,
];

pub const FONT_UI: Font = Font {
    family: iced::font::Family::Name("Inter"),
    weight: Weight::Normal,
    ..Font::DEFAULT
};

pub const FONT_UI_MEDIUM: Font = Font {
    family: iced::font::Family::Name("Inter"),
    weight: Weight::Medium,
    ..Font::DEFAULT
};

pub const FONT_UI_SEMIBOLD: Font = Font {
    family: iced::font::Family::Name("Inter"),
    weight: Weight::Semibold,
    ..Font::DEFAULT
};

pub const FONT_UI_BOLD: Font = Font {
    family: iced::font::Family::Name("Inter"),
    weight: Weight::Bold,
    ..Font::DEFAULT
};

pub const FONT_DISPLAY: Font = Font {
    family: iced::font::Family::Name("Space Grotesk"),
    weight: Weight::Bold,
    ..Font::DEFAULT
};

pub const FONT_DISPLAY_MEDIUM: Font = Font {
    family: iced::font::Family::Name("Space Grotesk"),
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
        assert_eq!(ALL_FONT_BYTES.len(), 8);
        for bytes in ALL_FONT_BYTES {
            assert!(bytes.len() > 64_000, "font blob unexpectedly small");
            let sig = &bytes[..4];
            assert!(
                sig == [0x00, 0x01, 0x00, 0x00] || sig == b"OTTO",
                "expected TTF/OTF signature"
            );
        }
        assert_eq!(FONT_UI.weight, Weight::Normal);
        assert_eq!(FONT_DISPLAY.weight, Weight::Bold);
        assert_eq!(FONT_MONO_MEDIUM.weight, Weight::Medium);
    }
}
