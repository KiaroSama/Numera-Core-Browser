//! Engines & Updates view synced with real disk-installed status (clean, tooltip-free labels).

use core_domain::EngineFamily;
use core_updater::UpdateComponent;
use iced::{
    Element, Length,
    widget::{Column, space},
};

use crate::{
    LauncherApp, LauncherMessage,
    actions_helpers::find_installed_engine_binary,
    components::{
        badge_pill, card_frame, card_title, divider, format_bytes, hrow, mono_badge, muted_text,
        sc, styled_button, toggle_switch, ui_medium,
    },
    icons::{SHIELD_ICON_SVG, tinted_icon},
    managed_daemon::find_sibling_cli,
    state::{FocusTarget, InstallComponent},
    theme::{BadgeTone, ButtonVariant, InkVioletPalette},
};

impl LauncherApp {
    pub(crate) fn updates_view<'a>(
        &'a self,
        palette: &'a InkVioletPalette,
        scale: f32,
    ) -> Element<'a, LauncherMessage> {
        let check_all = styled_button(
            palette,
            "Check all updates",
            self.message_for(FocusTarget::CheckUpdates),
            ButtonVariant::Primary,
            self.focused_target() == FocusTarget::CheckUpdates,
            scale,
        );
        let toolbar = hrow(
            10.0,
            vec![
                check_all,
                hrow(
                    6.0,
                    vec![
                        tinted_icon(SHIELD_ICON_SVG, 16.0, palette.colors.state_ok).into(),
                        badge_pill(palette, "TUF v1.0.37", BadgeTone::Ok, scale),
                    ],
                )
                .into(),
                badge_pill(palette, "Rollback kept", BadgeTone::Neutral, scale),
            ],
        );

        let mut list = Column::new().spacing(14).width(Length::Fill).push(toolbar);

        for row in &self.update_panel().components {
            let name = component_name(row.component);
            let (installed, installed_tone) = if !row.installed_version.is_empty() {
                (format!("v{}", row.installed_version), BadgeTone::Ok)
            } else {
                let engine_opt = match row.component {
                    UpdateComponent::Chromium => Some(EngineFamily::Chromium),
                    UpdateComponent::Firefox => Some(EngineFamily::Firefox),
                    UpdateComponent::Core => None,
                };
                if engine_opt.and_then(find_installed_engine_binary).is_some() {
                    ("Installed".to_owned(), BadgeTone::Ok)
                } else {
                    ("Not installed".to_owned(), BadgeTone::Neutral)
                }
            };
            let available = row
                .available_version
                .as_deref()
                .map_or_else(|| "Not checked".to_owned(), |v| format!("v{v}"));

            let auto_toggle = toggle_switch(
                palette,
                "Auto-stable",
                row.auto_stable_enabled,
                LauncherMessage::ToggleAutoStable(row.component),
                false,
                scale,
            );

            let top = hrow(
                8.0,
                vec![
                    card_title(name, scale).into(),
                    mono_badge(palette, installed, installed_tone, scale),
                    mono_badge(
                        palette,
                        available,
                        if row.available_version.is_some() {
                            BadgeTone::Accent
                        } else {
                            BadgeTone::Neutral
                        },
                        scale,
                    ),
                    space().width(Length::Fill).into(),
                    auto_toggle,
                ],
            );

            let check_btn = styled_button(
                palette,
                "Check",
                LauncherMessage::CheckComponentUpdate(row.component),
                ButtonVariant::Secondary,
                false,
                scale,
            );
            let update_btn = styled_button(
                palette,
                "Update",
                LauncherMessage::ApplyComponentUpdate(row.component),
                ButtonVariant::Secondary,
                false,
                scale,
            );

            let mut card_col = Column::new()
                .spacing(10)
                .width(Length::Fill)
                .push(top)
                .push(hrow(8.0, vec![check_btn, update_btn]));
            if !row.status_message.is_empty() {
                card_col = card_col.push(muted_text(palette, &row.status_message, scale));
            }
            list = list.push(card_frame(palette, card_col));
        }

        list = list.push(self.modular_setup_card(palette, scale));
        list.into()
    }

    fn modular_setup_card<'a>(
        &'a self,
        palette: &'a InkVioletPalette,
        scale: f32,
    ) -> Element<'a, LauncherMessage> {
        let setup = self.modular_setup();
        let total = format_bytes(setup.total_estimated_bytes());

        let mut col = Column::new()
            .spacing(10)
            .width(Length::Fill)
            .push(card_title("Modular component setup", scale))
            .push(muted_text(
                palette,
                "Matches components currently detected on disk. Sizes are estimates until verified from release metadata.",
                scale,
            ))
            .push(divider(palette));

        for component in InstallComponent::ALL {
            let selected = setup.is_selected(component);
            let present = match component {
                InstallComponent::Cli => find_sibling_cli().is_some(),
                InstallComponent::Gui => true,
                InstallComponent::Chromium => {
                    find_installed_engine_binary(EngineFamily::Chromium).is_some()
                }
                InstallComponent::Firefox => {
                    find_installed_engine_binary(EngineFamily::Firefox).is_some()
                }
            };
            let estimate = format_bytes(component.estimated_bytes());
            let status_pill = if present {
                badge_pill(palette, "Installed", BadgeTone::Ok, scale)
            } else {
                badge_pill(palette, "Not installed", BadgeTone::Neutral, scale)
            };
            let sw = toggle_switch(
                palette,
                if selected { "On" } else { "Off" },
                selected,
                LauncherMessage::ToggleInstallComponent(component),
                false,
                scale,
            );
            col = col.push(hrow(
                10.0,
                vec![
                    Column::new()
                        .spacing(2)
                        .width(Length::Fill)
                        .push(ui_medium(component.label()).size(sc(13.5, scale)))
                        .push(muted_text(palette, component.description(), scale))
                        .into(),
                    status_pill,
                    mono_badge(palette, format!("~{estimate}"), BadgeTone::Neutral, scale),
                    sw,
                ],
            ));
        }

        col = col.push(divider(palette)).push(hrow(
            8.0,
            vec![
                ui_medium(format!("Estimated total: ~{total}"))
                    .size(sc(13.0, scale))
                    .into(),
                space().width(Length::Fill).into(),
                badge_pill(palette, "Downloaded on demand", BadgeTone::Accent, scale),
            ],
        ));

        card_frame(palette, col)
    }
}

const fn component_name(component: UpdateComponent) -> &'static str {
    match component {
        UpdateComponent::Core => "Core Runtime",
        UpdateComponent::Chromium => "Chromium",
        UpdateComponent::Firefox => "Firefox",
    }
}
