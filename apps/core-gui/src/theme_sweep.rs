//! Safe native Glimm silver theme sweep state, CSS ease curve, and single-capture frame container.
//! Exact timing and curve ported from `Numera Browser/dashboard/rust/theme_sweep.rs`.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use iced::{
    Background, Border, Color, Element, Length, Point, Rectangle, Shadow, Size, Theme,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget,
        layout::{Limits, Node},
        mouse,
        renderer::Quad,
        widget::{Operation, Tree},
    },
};

/// Exact duration from `Numera Browser/dashboard/rust/theme_sweep.rs`.
pub const SWEEP_DURATION: Duration = Duration::from_millis(680);

/// Captured RGBA snapshot of the previous theme before toggling.
#[derive(Clone)]
pub struct CapturedFrame {
    pub rgba: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
    pub id: u64,
}

impl std::fmt::Debug for CapturedFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CapturedFrame")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// State of an in-flight horizontal theme sweep transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeSweepState {
    pub started_at: Instant,
    /// `true` = Dark -> Light (sweeps Right-to-Left); `false` = Light -> Dark (sweeps Left-to-Right).
    pub from_dark: bool,
}

impl ThemeSweepState {
    #[must_use]
    pub fn start(from_dark: bool, now: Instant) -> Self {
        Self {
            started_at: now,
            from_dark,
        }
    }

    #[must_use]
    pub fn factor(&self, now: Instant) -> f32 {
        let elapsed = now.saturating_duration_since(self.started_at).as_secs_f32();
        (elapsed / SWEEP_DURATION.as_secs_f32()).clamp(0.0, 1.0)
    }

    #[must_use]
    pub fn elapsed_seconds(&self, now: Instant) -> f32 {
        now.saturating_duration_since(self.started_at).as_secs_f32()
    }

    #[must_use]
    pub fn eased_progress(&self, now: Instant) -> f32 {
        ease(f64::from(self.factor(now))) as f32
    }

    /// Exact cut fraction `[0.0, 1.0]` matching `theme_sweep.rs`: `(progress * 1.4 - 0.2).clamp(0, 1)`.
    #[must_use]
    pub fn cut_fraction(&self, now: Instant) -> f32 {
        (self.eased_progress(now) * 1.4 - 0.2).clamp(0.0, 1.0)
    }

    #[must_use]
    pub fn is_complete(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.started_at) >= SWEEP_DURATION
    }
}

/// Invert the x component of the CSS `ease` curve `(0.25, 0.1, 0.25, 1.0)`.
#[must_use]
pub fn ease(progress: f64) -> f64 {
    if progress <= 0.0 || progress >= 1.0 {
        return progress.clamp(0.0, 1.0);
    }
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..12 {
        let t = (low + high) * 0.5;
        let x = 0.75 * (1.0 - t) * t + t * t * t;
        if x < progress {
            low = t;
        } else {
            high = t;
        }
    }
    let t = (low + high) * 0.5;
    0.3 * (1.0 - t) * (1.0 - t) * t + 3.0 * (1.0 - t) * t * t + t * t * t
}

/// Computes `(old_clip, new_clip, band_center_x)` for the current frame.
#[must_use]
pub fn split_sweep_bounds(
    bounds: Rectangle,
    from_dark: bool,
    cut_fraction: f32,
) -> (Rectangle, Rectangle, f32) {
    let cut = cut_fraction.clamp(0.0, 1.0);
    if from_dark {
        let cut_x = bounds.x + bounds.width * (1.0 - cut);
        let old_w = (cut_x - bounds.x).max(0.0);
        let new_w = (bounds.x + bounds.width - cut_x).max(0.0);
        (
            Rectangle::new(
                Point::new(bounds.x, bounds.y),
                Size::new(old_w, bounds.height),
            ),
            Rectangle::new(Point::new(cut_x, bounds.y), Size::new(new_w, bounds.height)),
            cut_x,
        )
    } else {
        let cut_x = bounds.x + bounds.width * cut;
        let new_w = (cut_x - bounds.x).max(0.0);
        let old_w = (bounds.x + bounds.width - cut_x).max(0.0);
        (
            Rectangle::new(Point::new(cut_x, bounds.y), Size::new(old_w, bounds.height)),
            Rectangle::new(
                Point::new(bounds.x, bounds.y),
                Size::new(new_w, bounds.height),
            ),
            cut_x,
        )
    }
}

/// Lightweight fallback overlay drawn when no screenshot frame is available (e.g., unit tests).
pub struct SilverBandOverlay {
    from_dark: bool,
    progress: f32,
    cut: f32,
}

impl std::fmt::Debug for SilverBandOverlay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SilverBandOverlay")
            .field("from_dark", &self.from_dark)
            .field("progress", &self.progress)
            .field("cut", &self.cut)
            .finish()
    }
}

impl SilverBandOverlay {
    #[must_use]
    pub fn new(sweep: ThemeSweepState, now: Instant) -> Self {
        Self {
            from_dark: sweep.from_dark,
            progress: sweep.eased_progress(now),
            cut: sweep.cut_fraction(now),
        }
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for SilverBandOverlay {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &iced::Renderer, limits: &Limits) -> Node {
        Node::new(limits.resolve(Length::Fill, Length::Fill, Size::ZERO))
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &Theme,
        _style: &iced::advanced::renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let (_, _, cut_x) = split_sweep_bounds(bounds, self.from_dark, self.cut);
        let focus = (4.0 * self.progress * (1.0 - self.progress)).clamp(0.0, 1.0);
        let brightness = if self.from_dark { 0.85 } else { 1.0 };
        let visibility = 0.25 + 0.75 * focus;
        let slices: &[(f32, f32, f32, f32, f32)] = &[
            (110.0, 0.74, 0.76, 0.82, 0.10),
            (56.0, 0.84, 0.86, 0.91, 0.19),
            (22.0, 0.93, 0.94, 0.98, 0.34),
            (6.0, 1.0, 1.0, 1.0, 0.78),
        ];
        renderer.with_layer(bounds, |r| {
            for &(half_w, cr, cg, cb, alpha) in slices {
                r.fill_quad(
                    Quad {
                        bounds: Rectangle::new(
                            Point::new(cut_x - half_w, bounds.y),
                            Size::new(half_w * 2.0, bounds.height),
                        ),
                        border: Border::default(),
                        shadow: Shadow::default(),
                        snap: false,
                    },
                    Background::Color(Color::from_rgba(
                        cr * brightness,
                        cg * brightness,
                        cb * brightness,
                        alpha * visibility,
                    )),
                );
            }
        });
    }

    fn update(
        &mut self,
        _tree: &mut Tree,
        _event: &Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        _shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
    }

    fn operate(
        &mut self,
        _tree: &mut Tree,
        _layout: Layout<'_>,
        _renderer: &iced::Renderer,
        _operation: &mut dyn Operation,
    ) {
    }
}

use iced::Event;

impl<'a, Message: 'a> From<SilverBandOverlay> for Element<'a, Message> {
    fn from(overlay: SilverBandOverlay) -> Self {
        Self::new(overlay)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_split_and_sweep_state_match_contract() {
        assert_eq!(ease(-0.5), 0.0);
        assert_eq!(ease(0.0), 0.0);
        assert_eq!(ease(1.0), 1.0);
        let mid = ease(0.5);
        assert!(mid > 0.7 && mid < 0.88);

        let bounds = Rectangle::new(Point::new(0.0, 0.0), Size::new(1000.0, 700.0));
        let (old_rtl, new_rtl, cut_rtl) = split_sweep_bounds(bounds, true, 0.25);
        assert!((cut_rtl - 750.0).abs() < 0.01);
        assert!((old_rtl.width - 750.0).abs() < 0.01 && (new_rtl.width - 250.0).abs() < 0.01);
        let (old_ltr, new_ltr, cut_ltr) = split_sweep_bounds(bounds, false, 0.25);
        assert!((cut_ltr - 250.0).abs() < 0.01);
        assert!((new_ltr.width - 250.0).abs() < 0.01 && (old_ltr.width - 750.0).abs() < 0.01);

        let start = Instant::now();
        let sweep = ThemeSweepState::start(true, start);
        assert!(!sweep.is_complete(start));
        assert!(sweep.elapsed_seconds(start + Duration::from_millis(100)) >= 0.09);
        assert!(sweep.factor(start + Duration::from_millis(340)) > 0.4);
        assert!(sweep.eased_progress(start + Duration::from_millis(340)) > 0.5);
        assert!(ease(0.1) > 0.0 && ease(0.25) > 0.25 && ease(0.75) > 0.85 && ease(0.9) > 0.9);
        assert!(sweep.is_complete(start + SWEEP_DURATION));
        assert_eq!(sweep.cut_fraction(start + SWEEP_DURATION), 1.0);
        let frame = CapturedFrame {
            rgba: Arc::from([0u8; 4].as_slice()),
            width: 1,
            height: 1,
            id: 42,
        };
        assert!(format!("{frame:?}").contains("width: 1"));
        let overlay = SilverBandOverlay::new(sweep, start);
        assert_eq!(
            <SilverBandOverlay as Widget<(), Theme, iced::Renderer>>::size(&overlay),
            Size::new(Length::Fill, Length::Fill)
        );
        let _ = format!("{overlay:?}");
        let _el: Element<'_, ()> = overlay.into();
    }
}
