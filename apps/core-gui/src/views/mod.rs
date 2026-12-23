//! Responsive Ink-Violet shell combining sidebar rail, header bar, body, and status bar.

pub mod cache_view;
pub mod diagnostics_view;
pub mod donate_view;
pub mod profiles_view;
pub mod sidebar;
pub mod updates_view;

use iced::{
    Element, Length,
    widget::{Column, container, scrollable, space},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{badge_pill, dir_row, divider, muted_text, styled_button, tech_badge, ui_text},
    state::{CORE_VERSION, FocusTarget, UiLocale, UiView, theme_mode_label, translate},
    theme::{BadgeTone, ButtonVariant, page_style},
};

impl LauncherApp {
    pub fn view(&self) -> Element<'_, LauncherMessage> {
        let locale = self.locale();
        let palette = self.palette();

        let active_title = self.active_view().label(locale);
        let theme_btn = styled_button(
            palette,
            locale,
            theme_mode_label(locale, self.chrome_theme().mode),
            self.message_for(FocusTarget::SwitchTheme),
            ButtonVariant::Secondary,
            self.focused_target() == FocusTarget::SwitchTheme,
        );
        let locale_btn = styled_button(
            palette,
            locale,
            match locale {
                UiLocale::EnglishLtr => "\u{200f}\u{2067}فارسی\u{2069}",
                UiLocale::PersianRtl => "English",
            },
            LauncherMessage::SetLocale(match locale {
                UiLocale::EnglishLtr => UiLocale::PersianRtl,
                UiLocale::PersianRtl => UiLocale::EnglishLtr,
            }),
            ButtonVariant::Ghost,
            false,
        );
        let refresh_btn = styled_button(
            palette,
            locale,
            translate(locale, "Refresh", "\u{200f}\u{2067}تازه‌سازی\u{2069}"),
            LauncherMessage::RefreshFromDaemon,
            ButtonVariant::Ghost,
            false,
        );

        let header = dir_row(
            locale,
            10.0,
            vec![
                ui_text(locale, active_title).size(20).into(),
                tech_badge(palette, format!("v{CORE_VERSION}"), BadgeTone::Accent),
                space().width(Length::Fill).into(),
                refresh_btn,
                theme_btn,
                locale_btn,
            ],
        );

        let active_body = match self.active_view() {
            UiView::Profiles => self.profiles_view(),
            UiView::Updates => self.updates_view(),
            UiView::Cache => self.cache_view(),
            UiView::Diagnostics => self.diagnostics_view(),
            UiView::Donate => self.donate_section(),
        };

        let status_bar = dir_row(
            locale,
            10.0,
            vec![
                muted_text(palette, locale, self.last_status())
                    .width(Length::Fill)
                    .into(),
                badge_pill(
                    palette,
                    locale,
                    self.focused_target().accessible_label(locale),
                    BadgeTone::Neutral,
                ),
            ],
        );

        let main_column = Column::new()
            .spacing(14)
            .padding(20)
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

        let sidebar = self.sidebar_view();
        let shell = dir_row(locale, 0.0, vec![sidebar, main_pane]);

        container(shell)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| main_style)
            .into()
    }
}
