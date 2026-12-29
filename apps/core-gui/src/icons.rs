//! Embedded brand icon, authentic multi-color Chromium/Firefox emblems, and monochrome UI SVGs.

use std::{cell::RefCell, collections::HashMap, io::Cursor};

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

// Official Numera Chrome and Numera Firefox multi-color emblems (full color).
pub const ENGINE_CHROMIUM_SVG: &[u8] = include_bytes!("../../../assets/branding/numera-chrome.svg");
pub const ENGINE_FIREFOX_SVG: &[u8] = include_bytes!("../../../assets/branding/numera-firefox.svg");

pub const REFRESH_ICON_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M20 7a8 8 0 1 0 0 10M20 3v5h-5"/></svg>"##;
pub const SHIELD_ICON_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3 3 6v6c0 5 9 9 9 9s9-4 9-9V6l-9-3Zm-5 9 3 3 7-7"/></svg>"##;
pub const EXTERNAL_LINK_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M14 5h5v5M10 14 19 5M19 14v4a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2h4"/></svg>"##;

// Non-degenerate filled <rect> prevents usvg/tiny-skia from dropping a 0-height stroke path.
pub const WIN_MINIMIZE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect x="2.5" y="7.25" width="11" height="1.5" rx="0.75" fill="#ffffff"/></svg>"##;
pub const WIN_MAXIMIZE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.4"><rect x="3.5" y="3.5" width="9" height="9" rx="1"/></svg>"##;
pub const WIN_RESTORE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.3"><rect x="3" y="5.5" width="7.5" height="7.5" rx="0.8"/><path d="M5.5 5.5V4a1 1 0 0 1 1-1H12a1 1 0 0 1 1 1v5.5a1 1 0 0 1-1 1h-1.5"/></svg>"##;
pub const WIN_CLOSE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#ffffff" stroke-width="1.45" stroke-linecap="round"><path d="M4 4l8 8M12 4l-8 8"/></svg>"##;
pub const PANEL_LEFT_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="2"/><path d="M9 3v18"/></svg>"##;

/// Decode a PNG image into straight 8-bit RGBA pixels `(rgba, width, height)`.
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

thread_local! {
    static SVG_HANDLES: RefCell<HashMap<usize, svg::Handle>> = RefCell::new(HashMap::new());
}

fn cached_svg_handle(bytes: &'static [u8]) -> svg::Handle {
    let key = bytes.as_ptr() as usize;
    SVG_HANDLES.with(|cache| {
        cache
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| svg::Handle::from_memory(bytes))
            .clone()
    })
}

/// Render a monochrome SVG icon tinted to the given color.
pub fn tinted_icon<'a>(bytes: &'static [u8], size: f32, color: Color) -> svg::Svg<'a> {
    svg(cached_svg_handle(bytes))
        .width(size)
        .height(size)
        .content_fit(ContentFit::Contain)
        .style(move |_, _| svg::Style { color: Some(color) })
}

/// Render a full-color SVG emblem preserving native gradients and fills.
pub fn full_color_icon<'a>(bytes: &'static [u8], size: f32) -> svg::Svg<'a> {
    svg(cached_svg_handle(bytes))
        .width(size)
        .height(size)
        .content_fit(ContentFit::Contain)
        .style(|_, _| svg::Style { color: None })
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

    #[test]
    fn multi_color_and_window_control_icons_construct() {
        let _ = full_color_icon(ENGINE_CHROMIUM_SVG, 28.0);
        let _ = full_color_icon(ENGINE_FIREFOX_SVG, 28.0);
        let _ = tinted_icon(WIN_MINIMIZE_SVG, 14.0, Color::WHITE);
        let _ = tinted_icon(WIN_MAXIMIZE_SVG, 14.0, Color::WHITE);
        let _ = tinted_icon(WIN_RESTORE_SVG, 14.0, Color::WHITE);
        let _ = tinted_icon(WIN_CLOSE_SVG, 14.0, Color::WHITE);
        let _ = tinted_icon(EXTERNAL_LINK_SVG, 14.0, Color::WHITE);
        assert!(std::str::from_utf8(WIN_MINIMIZE_SVG).is_ok_and(|s| s.contains("<rect")));
    }

    #[test]
    fn decode_window_icon_handles_rgb_gray_and_gray_alpha() {
        fn encode(color: ColorType, data: &[u8]) -> Vec<u8> {
            let mut out = Vec::new();
            let mut enc = png::Encoder::new(&mut out, 1, 1);
            enc.set_color(color);
            enc.set_depth(png::BitDepth::Eight);
            if let Ok(mut writer) = enc.write_header() {
                let _ = writer.write_image_data(data);
            }
            out
        }
        assert_eq!(
            decode_window_icon_rgba(&encode(ColorType::Rgb, &[1, 2, 3])),
            Some((vec![1, 2, 3, 255], 1, 1))
        );
        assert_eq!(
            decode_window_icon_rgba(&encode(ColorType::Grayscale, &[9])),
            Some((vec![9, 9, 9, 255], 1, 1))
        );
        assert_eq!(
            decode_window_icon_rgba(&encode(ColorType::GrayscaleAlpha, &[7, 128])),
            Some((vec![7, 7, 7, 128], 1, 1))
        );
    }
}
