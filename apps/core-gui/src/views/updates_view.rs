//! Updates view with per-component cards and modular first-run component chooser.

use core_updater::UpdateComponent;
use iced::{
    Element, Length,
    widget::{Column, space},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{
        badge_pill, card_frame, dir_align, dir_row, divider, format_bytes, muted_text,
        section_header, styled_button, tech_badge, ui_text,
    },
    state::{FocusTarget, InstallComponent, UiLocale, format_rtl_isolated, translate},
    theme::{BadgeTone, ButtonVariant},
};

impl LauncherApp {
    pub(crate) fn updates_view(&self) -> Element<'_, LauncherMessage> {
        let locale = self.locale();
        let palette = self.palette();
        let align = dir_align(locale);

        let header = section_header(
            palette,
            locale,
            translate(
                locale,
                "Component updates",
                "\u{200f}\u{2067}به‌روزرسانی اجزا\u{2069}",
            ),
            translate(
                locale,
                "Update Core, Chromium, and Firefox independently. Active browser sessions are never interrupted.",
                "\u{200f}\u{2067}هسته، \u{2066}Chromium\u{2069} و \u{2066}Firefox\u{2069} را جداگانه به‌روزرسانی کنید. نشست‌های فعال قطع نمی‌شوند.\u{2069}",
            ),
        );

        let mut list = Column::new()
            .spacing(12)
            .width(Length::Fill)
            .push(header)
            .push(dir_row(
                locale,
                8.0,
                vec![
                    styled_button(
                        palette,
                        locale,
                        FocusTarget::CheckUpdates.accessible_label(locale),
                        self.message_for(FocusTarget::CheckUpdates),
                        ButtonVariant::Primary,
                        self.focused_target() == FocusTarget::CheckUpdates,
                    ),
                    badge_pill(
                        palette,
                        locale,
                        translate(
                            locale,
                            "Guarded rollback kept",
                            "\u{200f}\u{2067}نسخهٔ بازگشت حفظ می‌شود\u{2069}",
                        ),
                        BadgeTone::Ok,
                    ),
                ],
            ));

        for row in &self.update_panel().components {
            let name = component_name(row.component);
            let installed = if row.installed_version.is_empty() {
                translate(locale, "Not reported", "\u{200f}\u{2067}گزارش نشده\u{2069}")
            } else {
                row.installed_version.as_str()
            };
            let available = row.available_version.as_deref().unwrap_or_else(|| {
                translate(locale, "Not reported", "\u{200f}\u{2067}گزارش نشده\u{2069}")
            });
            let auto_label = if row.auto_stable_enabled {
                translate(
                    locale,
                    "Auto-stable: On",
                    "\u{200f}\u{2067}پایدار خودکار: روشن\u{2069}",
                )
            } else {
                translate(
                    locale,
                    "Auto-stable: Off",
                    "\u{200f}\u{2067}پایدار خودکار: خاموش\u{2069}",
                )
            };

            let top = dir_row(
                locale,
                8.0,
                vec![
                    ui_text(locale, name).size(17).into(),
                    tech_badge(
                        palette,
                        format!("installed: {installed}"),
                        BadgeTone::Neutral,
                    ),
                    tech_badge(
                        palette,
                        format!("available: {available}"),
                        BadgeTone::Accent,
                    ),
                    space().width(Length::Fill).into(),
                    badge_pill(
                        palette,
                        locale,
                        auto_label,
                        if row.auto_stable_enabled {
                            BadgeTone::Ok
                        } else {
                            BadgeTone::Warn
                        },
                    ),
                ],
            );

            let buttons = dir_row(
                locale,
                8.0,
                vec![
                    styled_button(
                        palette,
                        locale,
                        match locale {
                            UiLocale::EnglishLtr => format!("Check {name}"),
                            UiLocale::PersianRtl => format_rtl_isolated("بررسی", name),
                        },
                        LauncherMessage::CheckComponentUpdate(row.component),
                        ButtonVariant::Secondary,
                        false,
                    ),
                    styled_button(
                        palette,
                        locale,
                        match locale {
                            UiLocale::EnglishLtr => format!("Update {name}"),
                            UiLocale::PersianRtl => format_rtl_isolated("به‌روزرسانی", name),
                        },
                        LauncherMessage::ApplyComponentUpdate(row.component),
                        ButtonVariant::Primary,
                        false,
                    ),
                    styled_button(
                        palette,
                        locale,
                        translate(
                            locale,
                            "Toggle auto-stable",
                            "\u{200f}\u{2067}تغییر پایدار خودکار\u{2069}",
                        ),
                        LauncherMessage::ToggleAutoStable(row.component),
                        ButtonVariant::Ghost,
                        false,
                    ),
                ],
            );

            let mut card_col = Column::new()
                .spacing(10)
                .align_x(align)
                .width(Length::Fill)
                .push(top)
                .push(buttons);
            if !row.status_message.is_empty() {
                card_col = card_col.push(muted_text(palette, locale, &row.status_message));
            }
            list = list.push(card_frame(palette, card_col));
        }

        list = list.push(divider(palette)).push(self.modular_setup_card());
        list.into()
    }

    fn modular_setup_card(&self) -> Element<'_, LauncherMessage> {
        let locale = self.locale();
        let palette = self.palette();
        let align = dir_align(locale);
        let setup = self.modular_setup();
        let total = format_bytes(setup.total_estimated_bytes());

        let mut col = Column::new()
            .spacing(10)
            .align_x(align)
            .width(Length::Fill)
            .push(ui_text(
                locale,
                translate(
                    locale,
                    "Modular Component Setup",
                    "\u{200f}\u{2067}انتخاب اجزای نصب\u{2069}",
                ),
            ).size(18))
            .push(muted_text(
                palette,
                locale,
                translate(
                    locale,
                    "Unselected engines are not downloaded. Sizes below are estimates until verified from release metadata.",
                    "\u{200f}\u{2067}موتورهای انتخاب‌نشده دانلود نمی‌شوند. حجم‌ها تا زمان دریافت اطلاعات انتشار تخمینی هستند.\u{2069}",
                ),
            ));

        for component in InstallComponent::ALL {
            let selected = setup.is_selected(component);
            let estimate = format_bytes(component.estimated_bytes());
            let size_badge = match locale {
                UiLocale::EnglishLtr => format!("~{estimate} (est.)"),
                UiLocale::PersianRtl => format_rtl_isolated("تخمینی:", &estimate),
            };
            let toggle_text = match (locale, selected) {
                (UiLocale::EnglishLtr, true) => "Selected",
                (UiLocale::EnglishLtr, false) => "Skipped",
                (UiLocale::PersianRtl, true) => "\u{200f}\u{2067}انتخاب‌شده\u{2069}",
                (UiLocale::PersianRtl, false) => "\u{200f}\u{2067}ردشده\u{2069}",
            };

            let item_row = dir_row(
                locale,
                8.0,
                vec![
                    Column::new()
                        .spacing(2)
                        .align_x(align)
                        .width(Length::Fill)
                        .push(ui_text(locale, component.label(locale)).size(15))
                        .push(muted_text(palette, locale, component.description(locale)))
                        .into(),
                    tech_badge(palette, size_badge, BadgeTone::Neutral),
                    styled_button(
                        palette,
                        locale,
                        toggle_text,
                        LauncherMessage::ToggleInstallComponent(component),
                        if selected {
                            ButtonVariant::PillActive
                        } else {
                            ButtonVariant::PillIdle
                        },
                        false,
                    ),
                ],
            );
            col = col.push(item_row);
        }

        let summary = match locale {
            UiLocale::EnglishLtr => format!("Estimated total download: ~{total} (est.)"),
            UiLocale::PersianRtl => format_rtl_isolated("مجموع حجم تخمینی:", &total),
        };
        col = col.push(divider(palette)).push(dir_row(
            locale,
            8.0,
            vec![
                ui_text(locale, summary).size(14).into(),
                space().width(Length::Fill).into(),
                badge_pill(
                    palette,
                    locale,
                    translate(
                        locale,
                        "Engines fetched on demand",
                        "\u{200f}\u{2067}دانلود موتورها در صورت نیاز\u{2069}",
                    ),
                    BadgeTone::Accent,
                ),
            ],
        ));

        card_frame(palette, col)
    }
}

fn component_name(component: UpdateComponent) -> &'static str {
    match component {
        UpdateComponent::Core => "Core",
        UpdateComponent::Chromium => "Chromium",
        UpdateComponent::Firefox => "Firefox",
    }
}
