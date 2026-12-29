//! Engines & Updates view synced with real disk-installed status and crisp card hierarchy.

use core_domain::EngineFamily;
use core_updater::UpdateComponent;
use iced::{
    Alignment, Element, Length,
    widget::{Column, container, space},
};

use crate::{
    LauncherApp, LauncherMessage,
    actions_helpers::find_installed_engine_binary,
    components::{
        badge_pill, card_frame, card_title, divider, format_bytes, hrow, icon_badge_pill,
        mono_badge, muted_text, sc, styled_button, toggle_switch, ui_medium,
    },
    icons::{
        BRAND_LOGO_SVG, ENGINE_CHROMIUM_SVG, ENGINE_FIREFOX_SVG, SHIELD_ICON_SVG, full_color_icon,
    },
    managed_daemon::find_sibling_cli,
    state::{FocusTarget, InstallComponent},
    theme::{BadgeTone, ButtonVariant, InkVioletPalette, raised_style},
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
                icon_badge_pill(
                    palette,
                    SHIELD_ICON_SVG,
                    palette.colors.state_ok,
                    "TUF v1.0.37",
                    BadgeTone::Ok,
                    scale,
                ),
                badge_pill(palette, "Rollback kept", BadgeTone::Neutral, scale),
            ],
        );

        let mut list = Column::new().spacing(14).width(Length::Fill).push(toolbar);

        for row in &self.update_panel().components {
            let name = component_name(row.component);
            let icon_svg = component_icon(row.component);
            let tile_style = raised_style(palette);
            let icon_tile = container(full_color_icon(icon_svg, 26.0))
                .width(40)
                .height(40)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(move |_| tile_style);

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
                10.0,
                vec![
                    icon_tile.into(),
                    Column::new()
                        .spacing(4)
                        .push(card_title(name, scale))
                        .push(hrow(
                            6.0,
                            vec![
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
                            ],
                        ))
                        .into(),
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

            let status_copy = if row.status_message.is_empty() {
                component_hint(row.component)
            } else {
                row.status_message.as_str()
            };

            let card_col = Column::new()
                .spacing(12)
                .width(Length::Fill)
                .push(top)
                .push(divider(palette))
                .push(hrow(
                    8.0,
                    vec![
                        muted_text(palette, status_copy, scale)
                            .width(Length::Fill)
                            .into(),
                        check_btn,
                        update_btn,
                    ],
                ));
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
            ));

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
            col = col.push(divider(palette)).push(hrow(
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
        UpdateComponent::Chromium => "Numera Chrome",
        UpdateComponent::Firefox => "Numera Firefox",
    }
}

const fn component_icon(component: UpdateComponent) -> &'static [u8] {
    match component {
        UpdateComponent::Core => BRAND_LOGO_SVG,
        UpdateComponent::Chromium => ENGINE_CHROMIUM_SVG,
        UpdateComponent::Firefox => ENGINE_FIREFOX_SVG,
    }
}

const fn component_hint(component: UpdateComponent) -> &'static str {
    match component {
        UpdateComponent::Core => "Signed launcher, daemon, CLI, and MCP runtime.",
        UpdateComponent::Chromium => "Patched Blink engine verified via signed TUF metadata.",
        UpdateComponent::Firefox => "Patched Gecko engine verified via signed TUF metadata.",
    }
}
