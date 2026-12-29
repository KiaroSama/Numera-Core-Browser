//! GoLogin-aligned shell: seamless 48 px titlebar, collapsible sidebar, inset rounded panel, Glimm sweep & entrance reveal.

pub mod cache_view;
pub mod diagnostics_view;
pub mod donate_view;
pub mod runtime_view;
pub mod sidebar;
pub mod titlebar;
pub mod updates_view;

use iced::{
    Border, Element, Length, Shadow,
    widget::{Column, container, scrollable, shader, stack},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{divider, heading_text, hrow, muted_text, sc},
    state::UiView,
    sweep_shader::GlimmSweepProgram,
    theme::{InkVioletPalette, page_style, rail_style, scrollbar_style},
    theme_sweep::SilverBandOverlay,
    window_motion::{close_fallback_overlay, open_veil_overlay},
};

impl LauncherApp {
    pub fn view(&self) -> Element<'_, LauncherMessage> {
        if let Some(motion) = self.active_window_motion()
            && motion.is_closing()
        {
            let now = self.motion_now();
            let t = motion.eased_progress(now);
            let alpha = (1.0 - t).clamp(0.0, 1.0);
            let scale = 1.0 - 0.015 * t;
            let y_offset = 0.012 * t;
            return match motion {
                crate::window_motion::WindowMotionState::Closing {
                    frame: Some(frame), ..
                } => shader(GlimmSweepProgram::close_fade(
                    frame.clone(),
                    alpha,
                    scale,
                    y_offset,
                ))
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
                _ => stack![
                    self.render_shell(self.palette()),
                    close_fallback_overlay(motion, now, self.palette())
                ]
                .into(),
            };
        }

        let base_view = self.render_shell(self.palette());
        if let Some(sweep) = self.active_sweep() {
            let overlay: Element<'_, LauncherMessage> = if let Some(frame) = self.sweep_frame() {
                shader(GlimmSweepProgram {
                    frame: frame.clone(),
                    from_dark: sweep.from_dark,
                    progress: sweep.eased_progress(self.sweep_now),
                    seconds: sweep.elapsed_seconds(self.sweep_now),
                    cut: sweep.cut_fraction(self.sweep_now),
                    close_fade: false,
                })
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
            } else {
                SilverBandOverlay::new(sweep, self.sweep_now).into()
            };
            return stack![base_view, overlay].into();
        }
        if let Some(motion) = self.active_window_motion() {
            return stack![
                base_view,
                open_veil_overlay(motion, self.motion_now(), self.palette())
            ]
            .into();
        }
        base_view
    }

    fn render_shell<'a>(&'a self, palette: &'a InkVioletPalette) -> Element<'a, LauncherMessage> {
        let active = self.active_view();
        let scale = self.font_scale();
        let subtitle = match active {
            UiView::Runtime => "Choose a device preset and launch Numera Chrome or Numera Firefox.",
            UiView::Updates => "Check updates and manage installed components independently.",
            UiView::Cache => "Inspect and clean disposable files without touching profiles.",
            UiView::Diagnostics => "Appearance, text size, parity status, and redacted export.",
            UiView::Donate => "Project links and supported donation addresses.",
        };

        let header = Column::new()
            .spacing(3)
            .width(Length::Fill)
            .push(heading_text(active.label(), sc(21.0, scale)))
            .push(muted_text(palette, subtitle, scale));

        let active_body = match active {
            UiView::Runtime => self.runtime_view(palette, scale),
            UiView::Updates => self.updates_view(palette, scale),
            UiView::Cache => self.cache_view(palette, scale),
            UiView::Diagnostics => self.diagnostics_view(palette, scale),
            UiView::Donate => self.donate_section(palette, scale),
        };

        let scroll_content = container(active_body)
            .width(Length::Fill)
            .padding(iced::Padding {
                top: 0.0,
                right: 12.0,
                bottom: 16.0,
                left: 0.0,
            });
        let scroll = scrollable(scroll_content)
            .height(Length::Fill)
            .style(scrollbar_style(palette));

        let status_bar = hrow(
            10.0,
            vec![
                muted_text(palette, self.last_status(), scale)
                    .width(Length::Fill)
                    .into(),
            ],
        );

        let main_column = Column::new()
            .spacing(16)
            .padding([18, 22])
            .width(Length::Fill)
            .height(Length::Fill)
            .push(header)
            .push(divider(palette))
            .push(scroll)
            .push(divider(palette))
            .push(status_bar);

        // Inset rounded content panel matching GoLogin shell geometry.
        let c = palette.colors;
        let main_pane: Element<'_, LauncherMessage> = container(
            container(main_column)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(c.surface_page.into()),
                    text_color: Some(c.text_primary),
                    border: Border {
                        color: c.border_subtle,
                        width: 1.0,
                        radius: 10.0.into(),
                    },
                    shadow: Shadow::default(),
                    snap: true,
                }),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(iced::Padding {
            top: 0.0,
            right: 8.0,
            bottom: 8.0,
            left: 0.0,
        })
        .style(move |_| rail_style(palette))
        .into();

        let body = hrow(0.0, vec![self.sidebar_view_with(palette, scale), main_pane]);
        let shell = Column::new()
            .spacing(0)
            .width(Length::Fill)
            .height(Length::Fill)
            .push(self.titlebar_view(palette, scale))
            .push(body);

        let chrome_bg = page_style(palette);
        container(shell)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(palette.colors.bg_rail.into()),
                ..chrome_bg
            })
            .into()
    }
}
