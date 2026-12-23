//! Card-based Profiles view with isolated appearance, preset, and identity badges.

use iced::{
    Element, Length,
    widget::{Column, space},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{
        badge_pill, card_frame, dir_align, dir_row, empty_state_card, muted_text, section_header,
        styled_button, tech_badge, tech_text, ui_text,
    },
    state::{
        FocusTarget, appearance_label, engine_label, format_rtl_isolated, translate,
        truncate_commitment,
    },
    theme::{BadgeTone, ButtonVariant},
};

impl LauncherApp {
    pub(crate) fn profiles_view(&self) -> Element<'_, LauncherMessage> {
        let locale = self.locale();
        let palette = self.palette();
        let align = dir_align(locale);
        let engine = engine_label(self.selected_engine());

        let header = section_header(
            palette,
            locale,
            match locale {
                crate::state::UiLocale::EnglishLtr => format!("{engine} profiles"),
                crate::state::UiLocale::PersianRtl => format_rtl_isolated("پروفایل‌های", engine),
            },
            translate(
                locale,
                "Select a profile to launch or stop. Launcher theme changes never affect website identity.",
                "\u{200f}\u{2067}یک پروفایل را برای اجرا یا توقف انتخاب کنید. تغییر پوستهٔ برنامه بر هویت سایت‌ها اثر نمی‌گذارد.\u{2069}",
            ),
        );

        let filtered: Vec<_> = self
            .profiles()
            .iter()
            .filter(|row| row.engine_family == self.selected_engine())
            .collect();

        let launch_btn = styled_button(
            palette,
            locale,
            FocusTarget::LaunchProfile.accessible_label(locale),
            LauncherMessage::LaunchSelectedProfile,
            ButtonVariant::Primary,
            self.focused_target() == FocusTarget::LaunchProfile,
        );
        let stop_btn = styled_button(
            palette,
            locale,
            translate(
                locale,
                "Stop selected",
                "\u{200f}\u{2067}توقف پروفایل انتخاب‌شده\u{2069}",
            ),
            LauncherMessage::StopSelectedProfile,
            ButtonVariant::Danger,
            false,
        );

        let action_bar = if self.selected_profile_id().is_some() {
            dir_row(locale, 10.0, vec![launch_btn, stop_btn])
        } else {
            dir_row(locale, 10.0, vec![launch_btn])
        };

        let mut list = Column::new()
            .spacing(12)
            .width(Length::Fill)
            .push(header)
            .push(action_bar);

        if filtered.is_empty() {
            let refresh_action = styled_button(
                palette,
                locale,
                translate(
                    locale,
                    "Refresh from daemon",
                    "\u{200f}\u{2067}دریافت فهرست از سرویس\u{2069}",
                ),
                LauncherMessage::RefreshFromDaemon,
                ButtonVariant::Secondary,
                false,
            );
            list = list.push(empty_state_card(
                palette,
                locale,
                translate(
                    locale,
                    "No profiles for this engine",
                    "\u{200f}\u{2067}پروفایلی برای این موتور ثبت نشده است\u{2069}",
                ),
                translate(
                    locale,
                    "Start numera-core-daemon and register a profile with the CLI or MCP server, then refresh.",
                    "\u{200f}\u{2067}سرویس \u{2066}numera-core-daemon\u{2069} را اجرا کنید و یک پروفایل ثبت نمایید، سپس فهرست را تازه کنید.\u{2069}",
                ),
                Some(refresh_action),
            ));
            return list.into();
        }

        for profile in filtered {
            let selected = self.selected_profile_id() == Some(&profile.profile_id);
            let session_badge = if profile.active_session {
                badge_pill(
                    palette,
                    locale,
                    translate(locale, "Active", "\u{200f}\u{2067}فعال\u{2069}"),
                    BadgeTone::Ok,
                )
            } else {
                badge_pill(
                    palette,
                    locale,
                    translate(locale, "Idle", "\u{200f}\u{2067}آماده\u{2069}"),
                    BadgeTone::Neutral,
                )
            };
            let preset_text = if profile.device_preset_id.is_empty() {
                "default"
            } else {
                &profile.device_preset_id
            };
            let commitment = truncate_commitment(&profile.identity_seed_commitment);
            let select_label = match (locale, selected) {
                (crate::state::UiLocale::EnglishLtr, true) => "Selected",
                (crate::state::UiLocale::EnglishLtr, false) => "Select",
                (crate::state::UiLocale::PersianRtl, true) => "\u{200f}\u{2067}انتخاب‌شده\u{2069}",
                (crate::state::UiLocale::PersianRtl, false) => "\u{200f}\u{2067}انتخاب\u{2069}",
            };

            let title_row = dir_row(
                locale,
                8.0,
                vec![
                    ui_text(locale, &profile.display_name).size(17).into(),
                    space().width(Length::Fill).into(),
                    styled_button(
                        palette,
                        locale,
                        select_label,
                        LauncherMessage::SelectProfile(profile.profile_id.clone()),
                        if selected {
                            ButtonVariant::PillActive
                        } else {
                            ButtonVariant::Secondary
                        },
                        false,
                    ),
                ],
            );

            let badges_row = dir_row(
                locale,
                8.0,
                vec![
                    tech_badge(
                        palette,
                        engine_label(profile.engine_family),
                        BadgeTone::Accent,
                    ),
                    tech_badge(
                        palette,
                        format!("preset: {preset_text}"),
                        BadgeTone::Neutral,
                    ),
                    badge_pill(
                        palette,
                        locale,
                        appearance_label(locale, profile.website_appearance),
                        BadgeTone::Neutral,
                    ),
                    session_badge,
                ],
            );

            let identity_label = match locale {
                crate::state::UiLocale::EnglishLtr => format!("Identity ID: {commitment}"),
                crate::state::UiLocale::PersianRtl => {
                    format_rtl_isolated("شناسهٔ هویت:", &commitment)
                }
            };

            let card = card_frame(
                palette,
                Column::new()
                    .spacing(8)
                    .align_x(align)
                    .width(Length::Fill)
                    .push(title_row)
                    .push(badges_row)
                    .push(muted_text(
                        palette,
                        locale,
                        self.render_profile_path_label(profile),
                    ))
                    .push(tech_text(identity_label)),
            );
            list = list.push(card);
        }

        list.into()
    }
}
