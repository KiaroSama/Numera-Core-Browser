//! Responsive shell combining sidebar rail, header with Sun/Moon toggle, view body, and status bar.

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
    components::{badge_pill, divider, hrow, icon_button, muted_text, ui_text},
    icons::{MOON_ICON_SVG, REFRESH_ICON_SVG, SUN_ICON_SVG},
    state::{CORE_VERSION, FocusTarget, UiView},
    theme::{BadgeTone, ResolvedChromeMode, page_style},
};

impl LauncherApp {
    pub fn view(&self) -> Element<'_, LauncherMessage> {
        let palette = self.palette();
        let active_title = self.active_view().label();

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
            10.0,
            vec![
                ui_text(active_title).size(19).into(),
                badge_pill(palette, format!("v{CORE_VERSION}"), BadgeTone::Accent),
                space().width(Length::Fill).into(),
                refresh_btn,
                theme_btn,
            ],
        );

        let active_body = match self.active_view() {
            UiView::Runtime => self.runtime_view(),
            UiView::Updates => self.updates_view(),
            UiView::Cache => self.cache_view(),
            UiView::Diagnostics => self.diagnostics_view(),
            UiView::Donate => self.donate_section(),
        };

        let status_bar = hrow(
            10.0,
            vec![
                muted_text(palette, self.last_status())
                    .width(Length::Fill)
                    .into(),
                badge_pill(
                    palette,
                    self.focused_target().accessible_label(),
                    BadgeTone::Neutral,
                ),
            ],
        );

        let main_column = Column::new()
            .spacing(16)
            .padding(22)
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

        let shell = hrow(0.0, vec![self.sidebar_view(), main_pane]);
        container(shell)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| main_style)
            .into()
    }
}
