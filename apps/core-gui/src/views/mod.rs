//! Responsive shell with single top header, compact Sun/Moon toggle, and Glimm silver theme sweep.

pub mod cache_view;
pub mod diagnostics_view;
pub mod donate_view;
pub mod runtime_view;
pub mod sidebar;
pub mod updates_view;

use iced::{
    Element, Length,
    widget::{Column, container, scrollable, space},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{badge_pill, divider, heading_text, hrow, icon_button, muted_text},
    icons::{MOON_ICON_SVG, REFRESH_ICON_SVG, SUN_ICON_SVG},
    state::{FocusTarget, UiView},
    theme::{BadgeTone, InkVioletPalette, ResolvedChromeMode, page_style},
    theme_sweep::ThemeSweepOverlay,
};

impl LauncherApp {
    pub fn view(&self) -> Element<'_, LauncherMessage> {
        let new_view = self.render_shell(self.palette());
        if let (Some(sweep), Some(old_palette)) = (self.active_sweep(), self.previous_palette()) {
            let old_view = self.render_shell(old_palette);
            return ThemeSweepOverlay::new(old_view, new_view, sweep, self.sweep_now).into();
        }
        new_view
    }

    fn render_shell<'a>(&'a self, palette: &'a InkVioletPalette) -> Element<'a, LauncherMessage> {
        let active = self.active_view();
        let subtitle = match active {
            UiView::Runtime => "Choose a device preset and launch Chromium or Firefox.",
            UiView::Updates => "Update components independently without interrupting sessions.",
            UiView::Cache => "Inspect and clean disposable files safely.",
            UiView::Diagnostics => "Inspect parity status and export redacted diagnostics.",
            UiView::Donate => "Project links and supported donation addresses.",
        };

        // Dark mode shows Sun (click -> Light); Light mode shows Moon (click -> Dark).
        let theme_icon = match palette.resolved_mode {
            ResolvedChromeMode::Dark => SUN_ICON_SVG,
            ResolvedChromeMode::Light => MOON_ICON_SVG,
        };
        let theme_btn = icon_button(
            palette,
            theme_icon,
            self.message_for(FocusTarget::SwitchTheme),
            self.focused_target() == FocusTarget::SwitchTheme,
        );
        let refresh_btn = icon_button(
            palette,
            REFRESH_ICON_SVG,
            LauncherMessage::RefreshFromDaemon,
            false,
        );

        let header = hrow(
            12.0,
            vec![
                Column::new()
                    .spacing(2)
                    .width(Length::Fill)
                    .push(heading_text(active.label(), 20.0))
                    .push(muted_text(palette, subtitle))
                    .into(),
                refresh_btn,
                theme_btn,
            ],
        );

        let active_body = match active {
            UiView::Runtime => self.runtime_view(palette),
            UiView::Updates => self.updates_view(palette),
            UiView::Cache => self.cache_view(palette),
            UiView::Diagnostics => self.diagnostics_view(palette),
            UiView::Donate => self.donate_section(palette),
        };

        let status_bar = hrow(
            10.0,
            vec![
                muted_text(palette, self.last_status())
                    .width(Length::Fill)
                    .into(),
                space().width(0).into(),
                badge_pill(
                    palette,
                    self.focused_target().accessible_label(),
                    BadgeTone::Neutral,
                ),
            ],
        );

        let main_column = Column::new()
            .spacing(16)
            .padding([18, 24])
            .width(Length::Fill)
            .height(Length::Fill)
            .push(header)
            .push(divider(palette))
            .push(scrollable(container(active_body).width(Length::Fill)).height(Length::Fill))
            .push(divider(palette))
            .push(status_bar);

        let main_style = page_style(palette);
        let main_pane: Element<'_, LauncherMessage> = container(main_column)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| main_style)
            .into();

        let shell = hrow(0.0, vec![self.sidebar_view_with(palette), main_pane]);
        container(shell)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| main_style)
            .into()
    }
}
