//! Storage & Cache view for safe, lease-guarded inspection and cleanup.

use core_contracts::CacheCategory;
use iced::{
    Element, Length,
    widget::{Column, space},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{
        badge_pill, card_frame, dir_align, dir_row, empty_state_card, format_bytes, muted_text,
        section_header, styled_button, tech_badge, ui_text,
    },
    state::{FocusTarget, UiLocale, cache_category_label, format_rtl_isolated, translate},
    theme::{BadgeTone, ButtonVariant},
};

impl LauncherApp {
    pub(crate) fn cache_view(&self) -> Element<'_, LauncherMessage> {
        let locale = self.locale();
        let palette = self.palette();
        let align = dir_align(locale);
        let cache = self.cache_panel();

        let header = section_header(
            palette,
            locale,
            translate(
                locale,
                "Storage & Cache",
                "\u{200f}\u{2067}حافظه و کش\u{2069}",
            ),
            translate(
                locale,
                "Inspect and reclaim disposable update and scratch files without touching active sessions.",
                "\u{200f}\u{2067}فایل‌های موقت و کش را بدون دست‌زدن به نشست‌های فعال بررسی و پاک‌سازی کنید.\u{2069}",
            ),
        );

        let safety_card = card_frame(
            palette,
            dir_row(
                locale,
                10.0,
                vec![
                    badge_pill(
                        palette,
                        locale,
                        translate(
                            locale,
                            "Protected",
                            "\u{200f}\u{2067}محافظت‌شده\u{2069}",
                        ),
                        BadgeTone::Ok,
                    ),
                    muted_text(
                        palette,
                        locale,
                        translate(
                            locale,
                            "Active profiles, cookies, credentials, history, and leased sessions are never touched.",
                            "\u{200f}\u{2067}پروفایل‌های فعال، کوکی‌ها، گذرواژه‌ها، تاریخچه و نشست‌های باز هرگز حذف نمی‌شوند.\u{2069}",
                        ),
                    )
                    .width(Length::Fill)
                    .into(),
                ],
            ),
        );

        let actions = dir_row(
            locale,
            10.0,
            vec![
                styled_button(
                    palette,
                    locale,
                    FocusTarget::InspectCache.accessible_label(locale),
                    LauncherMessage::InspectCache,
                    ButtonVariant::Primary,
                    self.focused_target() == FocusTarget::InspectCache,
                ),
                styled_button(
                    palette,
                    locale,
                    translate(
                        locale,
                        "Preview (Dry Run)",
                        "\u{200f}\u{2067}پیش‌نمایش پاک‌سازی\u{2069}",
                    ),
                    LauncherMessage::PurgeCache {
                        categories: None,
                        dry_run: true,
                    },
                    ButtonVariant::Secondary,
                    false,
                ),
                styled_button(
                    palette,
                    locale,
                    translate(locale, "Clean Cache", "\u{200f}\u{2067}پاک‌سازی کش\u{2069}"),
                    LauncherMessage::PurgeCache {
                        categories: None,
                        dry_run: false,
                    },
                    ButtonVariant::Danger,
                    false,
                ),
            ],
        );

        let mut list = Column::new()
            .spacing(12)
            .width(Length::Fill)
            .push(header)
            .push(safety_card)
            .push(actions);

        if let Some(purge) = &cache.last_purge {
            let reclaimed = format_bytes(purge.reclaimed_bytes);
            let banner_title = if purge.dry_run {
                translate(
                    locale,
                    "Last preview (no files deleted)",
                    "\u{200f}\u{2067}آخرین پیش‌نمایش (فایلی حذف نشد)\u{2069}",
                )
            } else {
                translate(
                    locale,
                    "Last cleanup summary",
                    "\u{200f}\u{2067}خلاصهٔ آخرین پاک‌سازی\u{2069}",
                )
            };
            let detail = match locale {
                UiLocale::EnglishLtr => format!(
                    "{reclaimed} across {} files ({} locked skipped).",
                    purge.deleted_files, purge.skipped_locked_count
                ),
                UiLocale::PersianRtl => format_rtl_isolated(
                    "حجم قابل بازیابی یا حذف‌شده:",
                    &format!(
                        "{reclaimed} | {} files | {} locked",
                        purge.deleted_files, purge.skipped_locked_count
                    ),
                ),
            };
            list = list.push(card_frame(
                palette,
                Column::new()
                    .spacing(4)
                    .align_x(align)
                    .push(ui_text(locale, banner_title).size(15))
                    .push(muted_text(palette, locale, detail)),
            ));
        }

        let Some(report) = &cache.report else {
            list = list.push(empty_state_card(
                palette,
                locale,
                translate(
                    locale,
                    "No cache scan yet",
                    "\u{200f}\u{2067}هنوز اسکنی انجام نشده است\u{2069}",
                ),
                translate(
                    locale,
                    "Run Scan Cache to inspect reclaimable space by category before cleaning.",
                    "\u{200f}\u{2067}برای مشاهدهٔ حجم قابل آزادسازی هر دسته، دکمهٔ اسکن کش را بزنید.\u{2069}",
                ),
                None,
            ));
            return list.into();
        };

        let total_size = format_bytes(report.total_bytes);
        let summary_row = dir_row(
            locale,
            10.0,
            vec![
                tech_badge(palette, format!("total: {total_size}"), BadgeTone::Accent),
                tech_badge(
                    palette,
                    format!("files: {}", report.file_count),
                    BadgeTone::Neutral,
                ),
                tech_badge(
                    palette,
                    format!("locked skipped: {}", report.skipped_locked_count),
                    if report.skipped_locked_count > 0 {
                        BadgeTone::Warn
                    } else {
                        BadgeTone::Ok
                    },
                ),
            ],
        );
        list = list.push(card_frame(palette, summary_row));

        let categories = [
            CacheCategory::StagedOldPackages,
            CacheCategory::StaleDownloads,
            CacheCategory::TempScratch,
            CacheCategory::OldLogs,
            CacheCategory::OrphanedSnapshots,
        ];
        for category in categories {
            let summary = report
                .categories
                .iter()
                .find(|entry| entry.category == category);
            let bytes = summary.map_or(0, |entry| entry.bytes);
            let files = summary.map_or(0, |entry| entry.file_count);
            let locked = summary.map_or(0, |entry| entry.skipped_locked_count);
            let size_text = format_bytes(bytes);
            let cat_row = dir_row(
                locale,
                10.0,
                vec![
                    ui_text(locale, cache_category_label(locale, category))
                        .size(15)
                        .into(),
                    space().width(Length::Fill).into(),
                    tech_badge(palette, size_text, BadgeTone::Accent),
                    tech_badge(palette, format!("{files} files"), BadgeTone::Neutral),
                    tech_badge(
                        palette,
                        format!("{locked} locked"),
                        if locked > 0 {
                            BadgeTone::Warn
                        } else {
                            BadgeTone::Neutral
                        },
                    ),
                ],
            );
            list = list.push(card_frame(palette, cat_row));
        }

        if !cache.status_message.is_empty() {
            list = list.push(muted_text(palette, locale, &cache.status_message));
        }
        list.into()
    }
}
