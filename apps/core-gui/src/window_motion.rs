//! Calm startup reveal (`320 ms` cubic-out) and close fade-out (`220 ms` cubic-in) state and overlays.
#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use iced::{
    Border, Color, Element, Length, Shadow,
    widget::{container, space},
    window,
};

use crate::{theme::InkVioletPalette, theme_sweep::CapturedFrame};

/// Calm startup reveal duration matching desktop motion feel.
pub const OPEN_MOTION_DURATION: Duration = Duration::from_millis(320);

/// Calm close fade-out duration so the window exits smoothly instead of snapping shut.
pub const CLOSE_MOTION_DURATION: Duration = Duration::from_millis(220);

#[derive(Debug, Clone)]
pub enum WindowMotionState {
    Opening {
        started_at: Instant,
    },
    Closing {
        started_at: Instant,
        window_id: window::Id,
        frame: Option<CapturedFrame>,
    },
}

impl WindowMotionState {
    #[must_use]
    pub fn start_open(now: Instant) -> Self {
        Self::Opening { started_at: now }
    }

    #[must_use]
    pub fn start_close(now: Instant, window_id: window::Id, frame: Option<CapturedFrame>) -> Self {
        Self::Closing {
            started_at: now,
            window_id,
            frame,
        }
    }

    #[must_use]
    pub fn is_closing(&self) -> bool {
        matches!(self, Self::Closing { .. })
    }

    #[must_use]
    pub fn closing_window_id(&self) -> Option<window::Id> {
        match self {
            Self::Closing { window_id, .. } => Some(*window_id),
            Self::Opening { .. } => None,
        }
    }

    #[must_use]
    pub fn raw_progress(&self, now: Instant) -> f32 {
        let (started_at, duration) = match self {
            Self::Opening { started_at } => (*started_at, OPEN_MOTION_DURATION),
            Self::Closing { started_at, .. } => (*started_at, CLOSE_MOTION_DURATION),
        };
        let elapsed = now.saturating_duration_since(started_at).as_secs_f32();
        let total = duration.as_secs_f32().max(0.001);
        (elapsed / total).clamp(0.0, 1.0)
    }

    /// Cubic ease-out for opening; cubic ease-in for closing.
    #[must_use]
    pub fn eased_progress(&self, now: Instant) -> f32 {
        let t = self.raw_progress(now);
        match self {
            Self::Opening { .. } => {
                let inv = 1.0 - t;
                1.0 - inv * inv * inv
            }
            Self::Closing { .. } => t * t * t,
        }
    }

    #[must_use]
    pub fn is_complete(&self, now: Instant) -> bool {
        self.raw_progress(now) >= 1.0
    }
}

/// Render a calm theme-matched opening veil overlay while revealing the shell.
#[must_use]
pub fn open_veil_overlay<'a, Message: 'a>(
    state: &WindowMotionState,
    now: Instant,
    palette: &InkVioletPalette,
) -> Element<'a, Message> {
    let alpha = (1.0 - state.eased_progress(now)).clamp(0.0, 1.0);
    let bg = Color {
        a: alpha,
        ..palette.colors.bg_rail
    };
    let glow = Color {
        a: alpha * 0.25,
        ..palette.colors.accent
    };
    container(space())
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            text_color: None,
            background: Some(bg.into()),
            border: Border {
                color: glow,
                width: if alpha > 0.04 { 1.0 } else { 0.0 },
                radius: 0.0.into(),
            },
            shadow: Shadow::default(),
            snap: true,
        })
        .into()
}

/// Render a solid-color fallback fade for close transitions without a captured frame.
#[must_use]
pub fn close_fallback_overlay<'a, Message: 'a>(
    state: &WindowMotionState,
    now: Instant,
    palette: &InkVioletPalette,
) -> Element<'a, Message> {
    let alpha = state.eased_progress(now).clamp(0.0, 1.0);
    let bg = Color {
        a: alpha,
        ..palette.colors.bg_rail
    };
    container(space())
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            text_color: None,
            background: Some(bg.into()),
            border: Border::default(),
            shadow: Shadow::default(),
            snap: true,
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::ChromeThemeMode;

    #[test]
    fn open_and_close_motion_curves_and_overlays_work() {
        let start = Instant::now();
        let open = WindowMotionState::start_open(start);
        assert!(!open.is_closing());
        assert_eq!(open.closing_window_id(), None);
        assert_eq!(open.eased_progress(start), 0.0);
        assert!(open.eased_progress(start + Duration::from_millis(160)) > 0.8);
        assert!(open.is_complete(start + OPEN_MOTION_DURATION));

        let id = window::Id::unique();
        let close = WindowMotionState::start_close(start, id, None);
        assert!(close.is_closing());
        assert_eq!(close.closing_window_id(), Some(id));
        assert_eq!(close.eased_progress(start), 0.0);
        assert!(close.eased_progress(start + Duration::from_millis(110)) < 0.2);
        assert!(close.is_complete(start + CLOSE_MOTION_DURATION));

        if let Ok(pal) = crate::theme::load_palette(ChromeThemeMode::Dark, true) {
            let _: Element<'_, ()> = open_veil_overlay(&open, start, &pal);
            let _: Element<'_, ()> = open_veil_overlay(&open, start + OPEN_MOTION_DURATION, &pal);
            let _: Element<'_, ()> =
                close_fallback_overlay(&close, start + Duration::from_millis(110), &pal);
        }
    }
}
