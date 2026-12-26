//! Responsive shell with frameless titlebar, font stepper, tooltips, and GPU Glimm sweep overlay.

pub mod cache_view;
pub mod diagnostics_view;
pub mod donate_view;
pub mod runtime_view;
pub mod sidebar;
pub mod titlebar;
pub mod updates_view;

use iced::{
    Alignment, Element, Length,
    widget::{Column, button, container, scrollable, shader, stack, text, tooltip},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{divider, heading_text, hrow, icon_button, muted_text, sc, with_tooltip},
    fonts::FONT_MONO_MEDIUM,
    icons::{MOON_ICON_SVG, REFRESH_ICON_SVG, SUN_ICON_SVG},
    state::{FocusTarget, UiView},
    sweep_shader::GlimmSweepProgram,
    theme::{
        ButtonVariant, InkVioletPalette, ResolvedChromeMode, button_style, page_style,
        scrollbar_style,
    },
    theme_sweep::SilverBandOverlay,
};

impl LauncherApp {
    pub fn view(&self) -> Element<'_, LauncherMessage> {
        let base_view = self.render_shell(self.palette());
        if let Some(sweep) = self.active_sweep() {
            let overlay: Element<'_, LauncherMessage> = if let Some(frame) = self.sweep_frame() {
                shader(GlimmSweepProgram {
                    frame: frame.clone(),
                    from_dark: sweep.from_dark,
                    progress: sweep.eased_progress(self.sweep_now),
                    seconds: sweep.elapsed_seconds(self.sweep_now),
                    cut: sweep.cut_fraction(self.sweep_now),
                })
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
            } else {
                SilverBandOverlay::new(sweep, self.sweep_now).into()
            };
            return stack![base_view, overlay].into();
        }
        base_view
    }

    fn render_shell<'a>(&'a self, palette: &'a InkVioletPalette) -> Element<'a, LauncherMessage> {
        let active = self.active_view();
        let scale = self.font_scale();
        let subtitle = match active {
            UiView::Runtime => "Choose a device preset and launch Chromium or Firefox.",
            UiView::Updates => "Check updates and manage installed components independently.",
            UiView::Cache => "Inspect and clean disposable files without touching profiles.",
            UiView::Diagnostics => "Appearance, font scale, parity status, and redacted export.",
            UiView::Donate => "Project links and supported donation addresses.",
        };

        let (theme_icon, theme_tip) = match palette.resolved_mode {
            ResolvedChromeMode::Dark => (SUN_ICON_SVG, "Switch to light theme"),
            ResolvedChromeMode::Light => (MOON_ICON_SVG, "Switch to dark theme"),
        };
        let theme_btn = icon_button(
            palette,
            theme_icon,
            theme_tip,
            self.message_for(FocusTarget::SwitchTheme),
            self.focused_target() == FocusTarget::SwitchTheme,
        );
        let refresh_btn = icon_button(
            palette,
            REFRESH_ICON_SVG,
            "Refresh runtime status (F5)",
            LauncherMessage::RefreshFromDaemon,
            false,
        );

        let font_stepper = self.font_size_stepper(palette, scale);

        let header = hrow(
            10.0,
            vec![
                Column::new()
                    .spacing(3)
                    .width(Length::Fill)
                    .push(heading_text(active.label(), sc(21.0, scale)))
                    .push(muted_text(palette, subtitle, scale))
                    .into(),
                font_stepper,
                refresh_btn,
                theme_btn,
            ],
        );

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

        let main_style = page_style(palette);
        let main_pane: Element<'_, LauncherMessage> = container(main_column)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| main_style)
            .into();

        let body = hrow(0.0, vec![self.sidebar_view_with(palette, scale), main_pane]);
        let shell = Column::new()
            .spacing(0)
            .width(Length::Fill)
            .height(Length::Fill)
            .push(self.titlebar_view(palette, scale))
            .push(divider(palette))
            .push(body);

        container(shell)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| main_style)
            .into()
    }

    fn font_size_stepper<'a>(
        &'a self,
        palette: &'a InkVioletPalette,
        scale: f32,
    ) -> Element<'a, LauncherMessage> {
        let pct = self.font_scale_pct();
        let dec_btn = with_tooltip(
            palette,
            button(
                container(
                    text("A-")
                        .font(FONT_MONO_MEDIUM)
                        .size(12.0)
                        .line_height(1.0),
                )
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .width(Length::Fill)
                .height(Length::Fill),
            )
            .on_press(LauncherMessage::DecreaseFontScale)
            .width(34)
            .height(40)
            .padding(0)
            .style(button_style(palette, ButtonVariant::Icon, false)),
            "Smaller text (Ctrl+-)",
            tooltip::Position::Bottom,
        );
        let reset_btn = with_tooltip(
            palette,
            button(
                container(
                    text(format!("{pct}%"))
                        .font(FONT_MONO_MEDIUM)
                        .size(11.5)
                        .line_height(1.0),
                )
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .width(Length::Fill)
                .height(Length::Fill),
            )
            .on_press(LauncherMessage::ResetFontScale)
            .width(48)
            .height(40)
            .padding(0)
            .style(button_style(palette, ButtonVariant::Icon, false)),
            "Reset text size to 100% (Ctrl+0)",
            tooltip::Position::Bottom,
        );
        let inc_btn = with_tooltip(
            palette,
            button(
                container(
                    text("A+")
                        .font(FONT_MONO_MEDIUM)
                        .size(12.5)
                        .line_height(1.0),
                )
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .width(Length::Fill)
                .height(Length::Fill),
            )
            .on_press(LauncherMessage::IncreaseFontScale)
            .width(34)
            .height(40)
            .padding(0)
            .style(button_style(palette, ButtonVariant::Icon, false)),
            "Larger text (Ctrl+=)",
            tooltip::Position::Bottom,
        );
        let _ = scale;
        hrow(4.0, vec![dec_btn, reset_btn, inc_btn]).into()
    }
}
