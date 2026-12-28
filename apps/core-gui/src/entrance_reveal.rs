//! Calm 340 ms cubic-out startup entrance reveal overlay (prevents abrupt launch snap).
#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use iced::{
    Border, Color, Element, Length, Shadow,
    widget::{container, space},
};

use crate::theme::InkVioletPalette;

/// Duration of the gentle startup fade-in reveal.
pub const ENTRANCE_DURATION: Duration = Duration::from_millis(340);

/// State for the one-shot startup entrance reveal overlay.
#[derive(Debug, Clone, Copy)]
pub struct EntranceRevealState {
    started_at: Instant,
    duration: Duration,
}

impl EntranceRevealState {
    #[must_use]
    pub fn start(now: Instant) -> Self {
        Self {
            started_at: now,
            duration: ENTRANCE_DURATION,
        }
    }

    #[must_use]
    pub fn raw_progress(&self, now: Instant) -> f32 {
        let elapsed = now.saturating_duration_since(self.started_at).as_secs_f32();
        let total = self.duration.as_secs_f32().max(0.001);
        (elapsed / total).clamp(0.0, 1.0)
    }

    /// Cubic ease-out so the reveal settles softly with zero bounce.
    #[must_use]
    pub fn eased_progress(&self, now: Instant) -> f32 {
        let t = self.raw_progress(now);
        let inv = 1.0 - t;
        1.0 - inv * inv * inv
    }

    /// Cover opacity fading smoothly from `1.0` to `0.0`.
    #[must_use]
    pub fn cover_alpha(&self, now: Instant) -> f32 {
        (1.0 - self.eased_progress(now)).clamp(0.0, 1.0)
    }

    #[must_use]
    pub fn is_complete(&self, now: Instant) -> bool {
        self.raw_progress(now) >= 1.0
    }
}

/// Lightweight full-window fading backdrop overlay using native `container` (zero extra Cargo features).
#[derive(Debug, Clone, Copy)]
pub struct EntranceRevealOverlay {
    cover_alpha: f32,
    bg_color: Color,
    accent_color: Color,
}

impl EntranceRevealOverlay {
    #[must_use]
    pub fn new(state: &EntranceRevealState, now: Instant, palette: &InkVioletPalette) -> Self {
        Self {
            cover_alpha: state.cover_alpha(now),
            bg_color: palette.colors.bg_rail,
            accent_color: palette.colors.accent,
        }
    }

    #[must_use]
    pub fn element<'a, Message: 'a>(self) -> Element<'a, Message> {
        let alpha = self.cover_alpha;
        let bg = Color {
            a: alpha,
            ..self.bg_color
        };
        let glow = Color {
            a: alpha * 0.22,
            ..self.accent_color
        };
        container(space())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| container::Style {
                text_color: None,
                background: Some(bg.into()),
                border: Border {
                    color: glow,
                    width: if alpha > 0.05 { 1.0 } else { 0.0 },
                    radius: 0.0.into(),
                },
                shadow: Shadow::default(),
                snap: true,
            })
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::ChromeThemeMode;

    #[test]
    fn entrance_reveal_eases_smoothly_and_finishes() {
        let start = Instant::now();
        let state = EntranceRevealState::start(start);
        assert_eq!(state.raw_progress(start), 0.0);
        assert!((state.cover_alpha(start) - 1.0).abs() < 0.001);
        assert!(!state.is_complete(start));

        let mid = start + Duration::from_millis(170);
        let alpha_mid = state.cover_alpha(mid);
        assert!(alpha_mid > 0.0 && alpha_mid < 0.3);

        let end = start + Duration::from_millis(340);
        assert_eq!(state.cover_alpha(end), 0.0);
        assert!(state.is_complete(end));

        if let Ok(pal) = crate::theme::load_palette(ChromeThemeMode::Dark, true) {
            let ov = EntranceRevealOverlay::new(&state, mid, &pal);
            assert!(ov.cover_alpha > 0.0 && ov.cover_alpha < 1.0);
            let _: Element<'_, ()> = ov.element();
        }
    }
}
