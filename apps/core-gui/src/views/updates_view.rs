//! Engines & Updates view with TUF v4 badge, guarded activation, and modular setup.

use core_updater::UpdateComponent;
use iced::{
    Color, Element, Length,
    widget::{Column, space},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{
        badge_pill, card_frame, divider, format_bytes, hrow, muted_text, section_header,
        styled_button, ui_text,
    },
    icons::{SHIELD_ICON_SVG, tinted_icon},
    state::{FocusTarget, InstallComponent},
    theme::{BadgeTone, ButtonVariant, color_or},
};

impl LauncherApp {
    pub(crate) fn updates_view(&self) -> Element<'_, LauncherMessage> {
        let palette = self.palette();
        let ok_color = color_or(&palette.state_ok, Color::WHITE);

        let header = section_header(
            palette,
            "Engines & Updates",
            "Update Core Runtime, Chromium, and Firefox independently without interrupting active sessions.",
        );

        let toolbar = hrow(
            10.0,
            vec![
                styled_button(
                    palette,
                    "Check Updates",
                    self.message_for(FocusTarget::CheckUpdates),
                    ButtonVariant::Primary,
                    self.focused_target() == FocusTarget::CheckUpdates,
                ),
                hrow(
                    6.0,
                    vec![
                        tinted_icon(SHIELD_ICON_SVG, 15.0, ok_color).into(),
                        badge_pill(palette, "TUF v4 Verified", BadgeTone::Ok),
                    ],
                )
                .into(),
                badge_pill(palette, "Guarded rollback kept", BadgeTone::Accent),
            ],
        );

        let mut list = Column::new()
            .spacing(14)
            .width(Length::Fill)
            .push(header)
            .push(toolbar);

        for row in &self.update_panel().components {
            let name = component_name(row.component);
            let installed = if row.installed_version.is_empty() {
                "Not installed".to_owned()
            } else {
                format!("v{}", row.installed_version)
            };
            let available = row
                .available_version
                .as_deref()
                .map_or_else(|| "Not checked".to_owned(), |v| format!("v{v}"));

            let top = hrow(
                8.0,
                vec![
                    ui_text(name).size(16).into(),
                    badge_pill(
                        palette,
                        format!("Installed: {installed}"),
                        BadgeTone::Neutral,
                    ),
                    badge_pill(
                        palette,
                        format!("Available: {available}"),
                        BadgeTone::Accent,
                    ),
                    space().width(Length::Fill).into(),
                    badge_pill(
                        palette,
                        if row.auto_stable_enabled {
                            "Auto-stable: On"
                        } else {
                            "Auto-stable: Off"
                        },
                        if row.auto_stable_enabled {
                            BadgeTone::Ok
                        } else {
                            BadgeTone::Warn
                        },
                    ),
                ],
            );

            let buttons = hrow(
                8.0,
                vec![
                    styled_button(
                        palette,
                        format!("Check {name}"),
                        LauncherMessage::CheckComponentUpdate(row.component),
                        ButtonVariant::Secondary,
                        false,
                    ),
                    styled_button(
                        palette,
                        format!("Update {name}"),
                        LauncherMessage::ApplyComponentUpdate(row.component),
                        ButtonVariant::Primary,
                        false,
                    ),
                    styled_button(
                        palette,
                        "Toggle auto-stable",
                        LauncherMessage::ToggleAutoStable(row.component),
                        ButtonVariant::Ghost,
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

        list = list.push(divider(palette)).push(self.modular_setup_card());
        list.into()
    }

    fn modular_setup_card(&self) -> Element<'_, LauncherMessage> {
        let palette = self.palette();
        let setup = self.modular_setup();
        let total = format_bytes(setup.total_estimated_bytes());

        let mut col = Column::new()
            .spacing(10)
            .width(Length::Fill)
            .push(ui_text("Modular Component Setup").size(17))
            .push(muted_text(
                palette,
                "Choose which components to install. Sizes are estimates until verified from release metadata.",
            ));

        for component in InstallComponent::ALL {
            let selected = setup.is_selected(component);
            let estimate = format_bytes(component.estimated_bytes());
            col = col.push(hrow(
                10.0,
                vec![
                    Column::new()
                        .spacing(2)
                        .width(Length::Fill)
                        .push(ui_text(component.label()).size(14))
                        .push(muted_text(palette, component.description()))
                        .into(),
                    badge_pill(palette, format!("~{estimate} (est.)"), BadgeTone::Neutral),
                    styled_button(
                        palette,
                        if selected { "Selected" } else { "Skipped" },
                        LauncherMessage::ToggleInstallComponent(component),
                        if selected {
                            ButtonVariant::PillActive
                        } else {
                            ButtonVariant::PillIdle
                        },
                        false,
                    ),
                ],
            ));
        }

        col = col.push(divider(palette)).push(hrow(
            8.0,
            vec![
                ui_text(format!("Estimated total download: ~{total} (est.)"))
                    .size(13)
                    .into(),
                space().width(Length::Fill).into(),
                badge_pill(palette, "Fetched on demand", BadgeTone::Accent),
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
