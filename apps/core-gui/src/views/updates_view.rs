//! Engines & Updates view with restrained button hierarchy, real pill toggle switches, and modular setup.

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
        styled_button, toggle_switch, ui_medium,
    },
    icons::{SHIELD_ICON_SVG, tinted_icon},
    state::{FocusTarget, InstallComponent},
    theme::{BadgeTone, ButtonVariant, InkVioletPalette},
};

impl LauncherApp {
    pub(crate) fn updates_view<'a>(
        &'a self,
        palette: &'a InkVioletPalette,
    ) -> Element<'a, LauncherMessage> {
        let toolbar = hrow(
            10.0,
            vec![
                styled_button(
                    palette,
                    "Check all updates",
                    self.message_for(FocusTarget::CheckUpdates),
                    ButtonVariant::Primary,
                    self.focused_target() == FocusTarget::CheckUpdates,
                ),
                hrow(
                    6.0,
                    vec![
                        tinted_icon(SHIELD_ICON_SVG, 15.0, palette.colors.state_ok).into(),
                        badge_pill(palette, "TUF v1.0.37", BadgeTone::Ok),
                    ],
                )
                .into(),
                badge_pill(palette, "Rollback kept", BadgeTone::Neutral),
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

            let top = hrow(
                8.0,
                vec![
                    card_title(name).into(),
                    mono_badge(palette, installed, installed_tone),
                    mono_badge(
                        palette,
                        available,
                        if row.available_version.is_some() {
                            BadgeTone::Accent
                        } else {
                            BadgeTone::Neutral
                        },
                    ),
                    space().width(Length::Fill).into(),
                    toggle_switch(
                        palette,
                        "Auto-stable",
                        row.auto_stable_enabled,
                        LauncherMessage::ToggleAutoStable(row.component),
                        false,
                    ),
                ],
            );

            let buttons = hrow(
                8.0,
                vec![
                    styled_button(
                        palette,
                        "Check",
                        LauncherMessage::CheckComponentUpdate(row.component),
                        ButtonVariant::Secondary,
                        false,
                    ),
                    styled_button(
                        palette,
                        "Update",
                        LauncherMessage::ApplyComponentUpdate(row.component),
                        ButtonVariant::Secondary,
                        false,
                    ),
                ],
            );

            let mut card_col = Column::new()
                .spacing(10)
                .width(Length::Fill)
                .push(top)
                .push(buttons);
            if !row.status_message.is_empty() {
                card_col = card_col.push(muted_text(palette, &row.status_message));
            }
            list = list.push(card_frame(palette, card_col));
        }

        list = list.push(self.modular_setup_card(palette));
        list.into()
    }

    fn modular_setup_card<'a>(
        &'a self,
        palette: &'a InkVioletPalette,
    ) -> Element<'a, LauncherMessage> {
        let setup = self.modular_setup();
        let total = format_bytes(setup.total_estimated_bytes());

        let mut col = Column::new()
            .spacing(10)
            .width(Length::Fill)
            .push(card_title("Modular Component Setup"))
            .push(muted_text(
                palette,
                "Select optional components to install. Sizes are estimates until verified from release metadata.",
            ))
            .push(divider(palette));

        for component in InstallComponent::ALL {
            let selected = setup.is_selected(component);
            let estimate = format_bytes(component.estimated_bytes());
            col = col.push(hrow(
                10.0,
                vec![
                    Column::new()
                        .spacing(1)
                        .width(Length::Fill)
                        .push(ui_medium(component.label()).size(13.5))
                        .push(muted_text(palette, component.description()))
                        .into(),
                    mono_badge(palette, format!("~{estimate}"), BadgeTone::Neutral),
                    toggle_switch(
                        palette,
                        if selected { "On" } else { "Off" },
                        selected,
                        LauncherMessage::ToggleInstallComponent(component),
                        false,
                    ),
                ],
            ));
        }

        col = col.push(divider(palette)).push(hrow(
            8.0,
            vec![
                ui_medium(format!("Estimated total: ~{total}"))
                    .size(13)
                    .into(),
                space().width(Length::Fill).into(),
                badge_pill(palette, "Downloaded on demand", BadgeTone::Accent),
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
