//! Safe native Glimm silver theme sweep ported from Numera Browser's `theme_sweep.rs`.
//! Uses `iced::advanced::Widget` dual-theme `with_layer` clipping and 0% idle CPU.

use std::time::{Duration, Instant};

use iced::{
    Background, Border, Color, Element, Event, Length, Point, Rectangle, Shadow, Size, Theme,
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
        // Dark -> Light sweeps Right-to-Left: right side reveals new (Light), left keeps old (Dark).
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
        // Light -> Dark sweeps Left-to-Right: left side reveals new (Dark), right keeps old (Light).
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

/// Dual-theme clipped overlay with Glimm's layered vertical silver shimmer band.
pub struct ThemeSweepOverlay<'a, Message> {
    old_view: Element<'a, Message>,
    new_view: Element<'a, Message>,
    from_dark: bool,
    progress: f32,
    cut: f32,
}

impl<'a, Message> std::fmt::Debug for ThemeSweepOverlay<'a, Message> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ThemeSweepOverlay")
            .field("from_dark", &self.from_dark)
            .field("progress", &self.progress)
            .field("cut", &self.cut)
            .finish_non_exhaustive()
    }
}

impl<'a, Message> ThemeSweepOverlay<'a, Message> {
    #[must_use]
    pub fn new(
        old_view: Element<'a, Message>,
        new_view: Element<'a, Message>,
        sweep: ThemeSweepState,
        now: Instant,
    ) -> Self {
        Self {
            old_view,
            new_view,
            from_dark: sweep.from_dark,
            progress: sweep.eased_progress(now),
            cut: sweep.cut_fraction(now),
        }
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for ThemeSweepOverlay<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.old_view), Tree::new(&self.new_view)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.old_view, &self.new_view]);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &iced::Renderer, limits: &Limits) -> Node {
        let size = limits.resolve(Length::Fill, Length::Fill, Size::ZERO);
        let child_limits = Limits::new(size, size);
        let old_node =
            self.old_view
                .as_widget_mut()
                .layout(&mut tree.children[0], renderer, &child_limits);
        let new_node =
            self.new_view
                .as_widget_mut()
                .layout(&mut tree.children[1], renderer, &child_limits);
        Node::with_children(size, vec![old_node, new_node])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        if let Some(new_layout) = layout.children().nth(1) {
            self.new_view.as_widget_mut().operate(
                &mut tree.children[1],
                new_layout,
                renderer,
                operation,
            );
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let Some(new_layout) = layout.children().nth(1) {
            self.new_view.as_widget_mut().update(
                &mut tree.children[1],
                event,
                new_layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if let Some(new_layout) = layout.children().nth(1) {
            self.new_view.as_widget().mouse_interaction(
                &tree.children[1],
                new_layout,
                cursor,
                viewport,
                renderer,
            )
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &iced::advanced::renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let (old_clip, new_clip, cut_x) = split_sweep_bounds(bounds, self.from_dark, self.cut);
        let mut children = layout.children();
        let Some(old_layout) = children.next() else {
            return;
        };
        let Some(new_layout) = children.next() else {
            return;
        };

        // 1. Render new theme underneath across the revealed clip region.
        if new_clip.width > 0.5 {
            renderer.with_layer(new_clip, |r| {
                self.new_view.as_widget().draw(
                    &tree.children[1],
                    r,
                    theme,
                    style,
                    new_layout,
                    cursor,
                    viewport,
                );
            });
        }

        // 2. Render old theme across the remaining un-swept clip region.
        if old_clip.width > 0.5 {
            renderer.with_layer(old_clip, |r| {
                self.old_view.as_widget().draw(
                    &tree.children[0],
                    r,
                    theme,
                    style,
                    old_layout,
                    cursor,
                    viewport,
                );
            });
        }

        // 3. Draw Glimm's layered vertical silver shimmer band + crisp specular crest.
        let focus = (4.0 * self.progress * (1.0 - self.progress)).clamp(0.0, 1.0);
        let brightness = if self.from_dark { 0.85 } else { 1.0 };
        let visibility = 0.25 + 0.75 * focus;

        // Soft trailing wake behind the sweep edge.
        let wake_w = 180.0 * (0.6 + 0.4 * focus);
        let wake_x = if self.from_dark {
            cut_x
        } else {
            cut_x - wake_w
        };
        renderer.with_layer(bounds, |r| {
            let slices: &[(f32, f32, f32, f32, f32)] = &[
                // (offset_from_cut, half_width, r, g, b)
                (0.0, 110.0, 0.74, 0.76, 0.82),
                (0.0, 56.0, 0.84, 0.86, 0.91),
                (0.0, 22.0, 0.93, 0.94, 0.98),
                (0.0, 6.0, 1.0, 1.0, 1.0),
            ];
            r.fill_quad(
                Quad {
                    bounds: Rectangle::new(
                        Point::new(wake_x, bounds.y),
                        Size::new(wake_w, bounds.height),
                    ),
                    border: Border::default(),
                    shadow: Shadow::default(),
                    snap: false,
                },
                Background::Color(Color::from_rgba(
                    0.78 * brightness,
                    0.80 * brightness,
                    0.86 * brightness,
                    0.09 * visibility,
                )),
            );
            let alphas = [0.10, 0.19, 0.34, 0.78];
            for (idx, &(_, half_w, cr, cg, cb)) in slices.iter().enumerate() {
                let alpha = alphas[idx] * visibility;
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
                        alpha,
                    )),
                );
            }
        });
    }
}

impl<'a, Message: 'a> From<ThemeSweepOverlay<'a, Message>> for Element<'a, Message> {
    fn from(overlay: ThemeSweepOverlay<'a, Message>) -> Self {
        Self::new(overlay)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_matches_cubic_bezier_endpoints_and_monotonicity() {
        assert_eq!(ease(-0.5), 0.0);
        assert_eq!(ease(0.0), 0.0);
        assert_eq!(ease(1.0), 1.0);
        assert_eq!(ease(1.5), 1.0);
        let mid = ease(0.5);
        assert!(mid > 0.7 && mid < 0.88, "CSS ease(0.5) ~ 0.802, got {mid}");
        assert!(ease(0.2) < ease(0.5) && ease(0.5) < ease(0.8));
    }

    #[test]
    fn split_bounds_sweep_rtl_for_dark_to_light_and_ltr_for_light_to_dark() {
        let bounds = Rectangle::new(Point::new(0.0, 0.0), Size::new(1000.0, 700.0));
        let (old_rtl, new_rtl, cut_rtl) = split_sweep_bounds(bounds, true, 0.25);
        assert!((cut_rtl - 750.0).abs() < 0.01);
        assert!((old_rtl.x - 0.0).abs() < 0.01 && (old_rtl.width - 750.0).abs() < 0.01);
        assert!((new_rtl.x - 750.0).abs() < 0.01 && (new_rtl.width - 250.0).abs() < 0.01);

        let (old_ltr, new_ltr, cut_ltr) = split_sweep_bounds(bounds, false, 0.25);
        assert!((cut_ltr - 250.0).abs() < 0.01);
        assert!((new_ltr.x - 0.0).abs() < 0.01 && (new_ltr.width - 250.0).abs() < 0.01);
        assert!((old_ltr.x - 250.0).abs() < 0.01 && (old_ltr.width - 750.0).abs() < 0.01);
    }

    #[test]
    fn sweep_state_completes_after_duration() {
        let start = Instant::now();
        let sweep = ThemeSweepState::start(true, start);
        assert!(!sweep.is_complete(start));
        assert_eq!(sweep.cut_fraction(start), 0.0);
        assert!(!sweep.is_complete(start + Duration::from_millis(200)));
        assert!(sweep.is_complete(start + SWEEP_DURATION));
        assert_eq!(sweep.cut_fraction(start + SWEEP_DURATION), 1.0);
    }

    #[test]
    fn overlay_widget_metadata_debug_and_tree_diff() {
        let start = Instant::now();
        let sweep = ThemeSweepState::start(false, start);
        let old_el: Element<'_, ()> = iced::widget::text("old").into();
        let new_el: Element<'_, ()> = iced::widget::text("new").into();
        let overlay =
            ThemeSweepOverlay::new(old_el, new_el, sweep, start + Duration::from_millis(120));
        let dbg = format!("{overlay:?}");
        assert!(dbg.contains("ThemeSweepOverlay"));
        assert_eq!(
            Widget::<(), Theme, iced::Renderer>::size(&overlay),
            Size::new(Length::Fill, Length::Fill)
        );
        let mut tree = Tree::new(Element::from(overlay));
        assert_eq!(tree.children.len(), 2);
        let old_el2: Element<'_, ()> = iced::widget::text("old2").into();
        let new_el2: Element<'_, ()> = iced::widget::text("new2").into();
        let overlay2 =
            ThemeSweepOverlay::new(old_el2, new_el2, sweep, start + Duration::from_millis(340));
        Widget::<(), Theme, iced::Renderer>::diff(&overlay2, &mut tree);
        assert_eq!(tree.children.len(), 2);
        let _as_el: Element<'_, ()> = overlay2.into();
    }
}
