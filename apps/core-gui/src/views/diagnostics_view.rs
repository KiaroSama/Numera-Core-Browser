//! Diagnostics view with build/identity info, theme/locale controls, and shortcuts.

use core_domain::ChromeThemeMode;
use iced::{Element, Length, widget::Column};

use crate::{
    LauncherApp, LauncherMessage,
    components::{
        badge_pill, card_frame, dir_align, dir_row, muted_text, section_header, styled_button,
        tech_badge, ui_text,
    },
    state::{
        CORE_VERSION, FocusTarget, UiLocale, appearance_label, engine_label, format_rtl_isolated,
        theme_mode_label, translate, truncate_commitment,
    },
    theme::{BadgeTone, ButtonVariant},
};

impl LauncherApp {
    pub(crate) fn diagnostics_view(&self) -> Element<'_, LauncherMessage> {
        let locale = self.locale();
        let palette = self.palette();
        let align = dir_align(locale);

        let header = section_header(
            palette,
            locale,
            translate(
                locale,
                "Diagnostics & Preferences",
                "\u{200f}\u{2067}عیب‌یابی و تنظیمات\u{2069}",
            ),
            translate(
                locale,
                "Export sanitized diagnostics, inspect build identity metadata, and adjust launcher appearance.",
                "\u{200f}\u{2067}گزارش عیب‌یابی پاک‌سازی‌شده را ذخیره کنید، مشخصات ساخت را ببینید و ظاهر لانچر را تنظیم نمایید.\u{2069}",
            ),
        );

        let active_profile = self
            .selected_profile_id()
            .and_then(|id| self.profiles().iter().find(|row| &row.profile_id == id));
        let preset = active_profile
            .map(|row| row.device_preset_id.as_str())
            .filter(|value| !value.is_empty())
            .unwrap_or("none");
        let commitment = active_profile.map_or_else(
            || "none".to_owned(),
            |row| truncate_commitment(&row.identity_seed_commitment),
        );
        let appearance = active_profile.map_or_else(
            || {
                translate(
                    locale,
                    "Site: Profile default",
                    "\u{200f}\u{2067}سایت: پیش‌فرض پروفایل\u{2069}",
                )
            },
            |row| appearance_label(locale, row.website_appearance),
        );

        let build_card = card_frame(
            palette,
            Column::new()
                .spacing(8)
                .align_x(align)
                .width(Length::Fill)
                .push(ui_text(
                    locale,
                    translate(
                        locale,
                        "Build & Identity Info",
                        "\u{200f}\u{2067}مشخصات ساخت و هویت\u{2069}",
                    ),
                ).size(17))
                .push(dir_row(
                    locale,
                    8.0,
                    vec![
                        tech_badge(palette, format!("Core v{CORE_VERSION}"), BadgeTone::Accent),
                        tech_badge(
                            palette,
                            format!("engine: {}", engine_label(self.selected_engine())),
                            BadgeTone::Neutral,
                        ),
                        tech_badge(palette, format!("preset: {preset}"), BadgeTone::Neutral),
                        tech_badge(palette, format!("identity: {commitment}"), BadgeTone::Neutral),
                        badge_pill(palette, locale, appearance, BadgeTone::Ok),
                    ],
                ))
                .push(muted_text(
                    palette,
                    locale,
                    translate(
                        locale,
                        "Only a truncated commitment prefix is shown here. Raw identity seeds never leave the daemon.",
                        "\u{200f}\u{2067}فقط پیشوند کوتاه‌شدهٔ شناسه نمایش داده می‌شود. کلید اصلی هویت از سرویس خارج نمی‌شود.\u{2069}",
                    ),
                )),
        );

        let theme_card = card_frame(
            palette,
            Column::new()
                .spacing(10)
                .align_x(align)
                .width(Length::Fill)
                .push(
                    ui_text(
                        locale,
                        translate(
                            locale,
                            "Theme & Language",
                            "\u{200f}\u{2067}پوسته و زبان\u{2069}",
                        ),
                    )
                    .size(17),
                )
                .push(dir_row(
                    locale,
                    8.0,
                    [
                        ChromeThemeMode::System,
                        ChromeThemeMode::Dark,
                        ChromeThemeMode::Light,
                    ]
                    .into_iter()
                    .map(|mode| {
                        styled_button(
                            palette,
                            locale,
                            theme_mode_label(locale, mode),
                            LauncherMessage::SetChromeThemeMode(mode),
                            if self.chrome_theme().mode == mode {
                                ButtonVariant::PillActive
                            } else {
                                ButtonVariant::PillIdle
                            },
                            false,
                        )
                    })
                    .collect(),
                ))
                .push(dir_row(
                    locale,
                    8.0,
                    vec![
                        styled_button(
                            palette,
                            locale,
                            "English (LTR)",
                            LauncherMessage::SetLocale(UiLocale::EnglishLtr),
                            if locale == UiLocale::EnglishLtr {
                                ButtonVariant::PillActive
                            } else {
                                ButtonVariant::PillIdle
                            },
                            false,
                        ),
                        styled_button(
                            palette,
                            locale,
                            "\u{200f}\u{2067}فارسی (\u{2066}RTL\u{2069})\u{2069}",
                            LauncherMessage::SetLocale(UiLocale::PersianRtl),
                            if locale == UiLocale::PersianRtl {
                                ButtonVariant::PillActive
                            } else {
                                ButtonVariant::PillIdle
                            },
                            false,
                        ),
                    ],
                )),
        );

        let export_card = card_frame(
            palette,
            Column::new()
                .spacing(8)
                .align_x(align)
                .width(Length::Fill)
                .push(ui_text(
                    locale,
                    translate(
                        locale,
                        "Export diagnostics",
                        "\u{200f}\u{2067}خروجی گزارش عیب‌یابی\u{2069}",
                    ),
                ).size(17))
                .push(muted_text(
                    palette,
                    locale,
                    translate(
                        locale,
                        "Writes a redacted JSON report to your local diagnostics folder with owner-only permissions on Unix.",
                        "\u{200f}\u{2067}یک گزارش \u{2066}JSON\u{2069} بدون اطلاعات محرمانه در پوشهٔ عیب‌یابی محلی ذخیره می‌کند.\u{2069}",
                    ),
                ))
                .push(styled_button(
                    palette,
                    locale,
                    FocusTarget::ExportDiagnostics.accessible_label(locale),
                    LauncherMessage::ExportDiagnostics,
                    ButtonVariant::Primary,
                    self.focused_target() == FocusTarget::ExportDiagnostics,
                )),
        );

        let shortcuts = card_frame(
            palette,
            Column::new()
                .spacing(6)
                .align_x(align)
                .width(Length::Fill)
                .push(
                    ui_text(
                        locale,
                        translate(
                            locale,
                            "Keyboard shortcuts",
                            "\u{200f}\u{2067}میان‌برهای صفحه‌کلید\u{2069}",
                        ),
                    )
                    .size(17),
                )
                .push(muted_text(
                    palette,
                    locale,
                    match locale {
                        UiLocale::EnglishLtr => "Tab / Shift+Tab: move focus ring".into(),
                        UiLocale::PersianRtl => {
                            format_rtl_isolated("جابه‌جایی فوکوس:", "Tab / Shift+Tab")
                        }
                    },
                ))
                .push(muted_text(
                    palette,
                    locale,
                    match locale {
                        UiLocale::EnglishLtr => "Enter / Space: activate focused control".into(),
                        UiLocale::PersianRtl => {
                            format_rtl_isolated("اجرای کنترل انتخاب‌شده:", "Enter / Space")
                        }
                    },
                ))
                .push(muted_text(
                    palette,
                    locale,
                    match locale {
                        UiLocale::EnglishLtr => "F5: refresh profiles from daemon".into(),
                        UiLocale::PersianRtl => {
                            format_rtl_isolated("دریافت مجدد فهرست پروفایل‌ها:", "F5")
                        }
                    },
                )),
        );

        Column::new()
            .spacing(12)
            .width(Length::Fill)
            .push(header)
            .push(build_card)
            .push(theme_card)
            .push(export_card)
            .push(shortcuts)
            .into()
    }
}
