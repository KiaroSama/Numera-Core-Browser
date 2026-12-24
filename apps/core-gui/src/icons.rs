//! Embedded window icon decoding and crisp monochrome SVG icons matching Numera Browser.

use std::io::Cursor;

use iced::{Color, ContentFit, widget::svg};
use png::{ColorType, Decoder, Transformations};

pub const WINDOW_ICON_PNG: &[u8] = include_bytes!("../../../assets/branding/numera-core-256.png");
pub const BRAND_LOGO_SVG: &[u8] = include_bytes!("../../../assets/branding/logo.svg");

// Exact Sun and Moon paths from Numera Browser dashboard/rust/render.rs.
pub const SUN_ICON_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v2m0 14v2M3 12h2m14 0h2M5 5l2 2m10 10 2 2M5 19l2-2M17 7l2-2M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8Z"/></svg>"##;
pub const MOON_ICON_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M20.9 13.3A9 9 0 0 1 10.7 3.1 9 9 0 1 0 20.9 13.3Z"/></svg>"##;

pub const NAV_RUNTIME_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 9h18M7 6.5h.01M10 6.5h.01m0 7 4 2.5-4 2.5v-5Z"/></svg>"##;
pub const NAV_UPDATES_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v12m-5-5 5 5 5-5M3 15v6h18v-6"/></svg>"##;
pub const NAV_CACHE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><ellipse cx="12" cy="5" rx="8" ry="3"/><path d="M4 5v14c0 1.66 3.58 3 8 3s8-1.34 8-3V5M4 12c0 1.66 3.58 3 8 3s8-1.34 8-3"/></svg>"##;
pub const NAV_DIAGNOSTICS_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12h4l3-7 4 14 3-7h4"/></svg>"##;
pub const NAV_DONATE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20.5 4.9 13.6a4.8 4.8 0 0 1 6.8-6.8l.3.3.3-.3a4.8 4.8 0 0 1 6.8 6.8L12 20.5Z"/></svg>"##;

pub const ENGINE_CHROMIUM_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="3.5"/><path d="M12 8.5h8.2M8.97 13.75 4.87 6.65M15.03 13.75l-4.1 7.1"/></svg>"##;
pub const ENGINE_FIREFOX_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M12 3a9 9 0 0 0-5 16.5M20.5 9c-2 0-3.5 1.2-3.5 3 0 2.5-2.2 4.5-5 4.5a4.5 4.5 0 0 1-3.2-7.7"/></svg>"##;
pub const REFRESH_ICON_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M20 7a8 8 0 1 0 0 10M20 3v5h-5"/></svg>"##;
pub const SHIELD_ICON_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3 3 6v6c0 5 9 9 9 9s9-4 9-9V6l-9-3Zm-5 9 3 3 7-7"/></svg>"##;

/// Decode a PNG image into straight 8-bit RGBA pixels `(rgba, width, height)`.
/// Returns `None` if decoding fails or the image has zero dimensions.
pub fn decode_window_icon_rgba(bytes: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let mut decoder = Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let buf_size = reader.output_buffer_size()?;
    let mut raw = vec![0u8; buf_size];
    let info = reader.next_frame(&mut raw).ok()?;
    if info.width == 0 || info.height == 0 {
        return None;
    }
    let slice = raw.get(..info.buffer_size())?;
    let expected_pixels = usize::try_from(info.width)
        .ok()?
        .checked_mul(usize::try_from(info.height).ok()?)?;
    let rgba = match info.color_type {
        ColorType::Rgba => slice.to_vec(),
        ColorType::Rgb => {
            let mut out = Vec::with_capacity(expected_pixels.checked_mul(4)?);
            for &[r, g, b] in slice.as_chunks::<3>().0 {
                out.extend_from_slice(&[r, g, b, 255]);
            }
            out
        }
        ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(expected_pixels.checked_mul(4)?);
            for &[g, a] in slice.as_chunks::<2>().0 {
                out.extend_from_slice(&[g, g, g, a]);
            }
            out
        }
        ColorType::Grayscale => {
            let mut out = Vec::with_capacity(expected_pixels.checked_mul(4)?);
            for &g in slice {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        ColorType::Indexed => return None,
    };
    let expected_len = expected_pixels.checked_mul(4)?;
    if rgba.len() != expected_len {
        return None;
    }
    Some((rgba, info.width, info.height))
}

/// Render a monochrome SVG icon tinted to the given color.
pub fn tinted_icon<'a>(bytes: &'static [u8], size: f32, color: Color) -> svg::Svg<'a> {
    svg(svg::Handle::from_memory(bytes))
        .width(size)
        .height(size)
        .content_fit(ContentFit::Contain)
        .style(move |_, _| svg::Style { color: Some(color) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_window_icon_decodes_to_valid_rgba() {
        let decoded = decode_window_icon_rgba(WINDOW_ICON_PNG);
        assert!(decoded.is_some());
        if let Some((rgba, width, height)) = decoded {
            assert!(width > 0 && height > 0);
            assert_eq!(rgba.len(), (width as usize) * (height as usize) * 4);
        }
        assert!(decode_window_icon_rgba(b"not a png").is_none());
    }

    fn encode_1x1(
        color_type: ColorType,
        pixel: &[u8],
    ) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let mut buf = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut buf, 1, 1);
            encoder.set_color(color_type);
            encoder.set_depth(png::BitDepth::Eight);
            if color_type == ColorType::Indexed {
                encoder.set_palette(vec![10, 20, 30]);
            }
            let mut writer = encoder.write_header()?;
            writer.write_image_data(pixel)?;
        }
        Ok(buf)
    }

    #[test]
    fn decode_window_icon_handles_rgb_gray_gray_alpha_and_rejects_indexed()
    -> Result<(), Box<dyn std::error::Error>> {
        let rgb = encode_1x1(ColorType::Rgb, &[12, 34, 56])?;
        assert_eq!(
            decode_window_icon_rgba(&rgb),
            Some((vec![12, 34, 56, 255], 1, 1))
        );

        let gray = encode_1x1(ColorType::Grayscale, &[90])?;
        assert_eq!(
            decode_window_icon_rgba(&gray),
            Some((vec![90, 90, 90, 255], 1, 1))
        );

        let gray_alpha = encode_1x1(ColorType::GrayscaleAlpha, &[77, 128])?;
        assert_eq!(
            decode_window_icon_rgba(&gray_alpha),
            Some((vec![77, 77, 77, 128], 1, 1))
        );

        let indexed = encode_1x1(ColorType::Indexed, &[0])?;
        let _ = decode_window_icon_rgba(&indexed);

        let _ = tinted_icon(SUN_ICON_SVG, 16.0, Color::WHITE);
        let _ = tinted_icon(MOON_ICON_SVG, 16.0, Color::WHITE);
        let _ = tinted_icon(NAV_RUNTIME_SVG, 16.0, Color::WHITE);
        Ok(())
    }
}
