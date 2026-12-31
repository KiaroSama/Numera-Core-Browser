//! Embedded brand window icon and straight 8-bit RGBA PNG decoder.

use std::io::Cursor;

use png::{ColorType, Decoder, Transformations};

pub const WINDOW_ICON_PNG: &[u8] = include_bytes!("../../../assets/branding/numera-core-256.png");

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
