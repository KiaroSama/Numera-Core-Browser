//! Storage & Cache view for lease-guarded inspection and safe cleanup with hover tooltips.

use core_contracts::CacheCategory;
use iced::{
    Element, Length,
    widget::{Column, space, tooltip},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{
        badge_pill, card_frame, card_title, empty_state_card, format_bytes, hrow, mono_badge,
        muted_text, sc, styled_button, ui_medium, with_tooltip,
    },
    state::{FocusTarget, cache_category_label},
    theme::{BadgeTone, ButtonVariant, InkVioletPalette},
};

impl LauncherApp {
    pub(crate) fn cache_view<'a>(
        &'a self,
        palette: &'a InkVioletPalette,
        scale: f32,
    ) -> Element<'a, LauncherMessage> {
        let cache = self.cache_panel();

        let safety_card = card_frame(
            palette,
            hrow(
                10.0,
                vec![
                    badge_pill(palette, "Lease-protected", BadgeTone::Ok, scale),
                    muted_text(
                        palette,
                        "Active profiles, cookies, credentials, history, and leased sessions are never touched.",
                        scale,
                    )
                    .width(Length::Fill)
                    .into(),
                    mono_badge(
                        palette,
                        format!("{} active", self.active_session_count()),
                        BadgeTone::Neutral,
                        scale,
                    ),
                ],
            ),
        );

        let scan_btn = with_tooltip(
            palette,
            styled_button(
                palette,
                "Scan cache",
                LauncherMessage::InspectCache,
                ButtonVariant::Primary,
                self.focused_target() == FocusTarget::InspectCache,
                scale,
            ),
            "Calculate reclaimable disposable files",
            tooltip::Position::Bottom,
        );
        let dry_btn = with_tooltip(
            palette,
            styled_button(
                palette,
                "Preview cleanup",
                LauncherMessage::PurgeCache {
                    categories: None,
                    dry_run: true,
                },
                ButtonVariant::Secondary,
                false,
                scale,
            ),
            "Show what would be removed without deleting files",
            tooltip::Position::Bottom,
        );
        let clean_btn = with_tooltip(
            palette,
            styled_button(
                palette,
                "Clean cache",
                LauncherMessage::PurgeCache {
                    categories: None,
                    dry_run: false,
                },
                ButtonVariant::Danger,
                false,
                scale,
            ),
            "Remove unleased temp files, stale downloads, and old logs",
            tooltip::Position::Bottom,
        );

        let mut list = Column::new()
            .spacing(14)
            .width(Length::Fill)
            .push(safety_card)
            .push(hrow(8.0, vec![scan_btn, dry_btn, clean_btn]));

        if let Some(purge) = &cache.last_purge {
            let title = if purge.dry_run {
                "Preview result (nothing deleted)"
            } else {
                "Cleanup summary"
            };
            let detail = format!(
                "{} across {} files ({} locked skipped).",
                format_bytes(purge.reclaimed_bytes),
                purge.deleted_files,
                purge.skipped_locked_count
            );
            list = list.push(card_frame(
                palette,
                Column::new()
                    .spacing(4)
                    .push(card_title(title, scale))
                    .push(muted_text(palette, detail, scale)),
            ));
        }

        let Some(report) = &cache.report else {
            list = list.push(empty_state_card(
                palette,
                "No scan yet",
                "Select Scan cache to measure reclaimable space across Temp, Stale Downloads, Staged Updates, Old Versions, and Logs.",
                scale,
            ));
            return list.into();
        };

        list = list.push(card_frame(
            palette,
            hrow(
                10.0,
                vec![
                    mono_badge(
                        palette,
                        format!("Total {}", format_bytes(report.total_bytes)),
                        BadgeTone::Accent,
                        scale,
                    ),
                    mono_badge(
                        palette,
                        format!("{} files", report.file_count),
                        BadgeTone::Neutral,
                        scale,
                    ),
                    mono_badge(
                        palette,
                        format!("{} locked", report.skipped_locked_count),
                        if report.skipped_locked_count > 0 {
                            BadgeTone::Warn
                        } else {
                            BadgeTone::Ok
                        },
                        scale,
                    ),
                ],
            ),
        ));

        let ordered = [
            CacheCategory::TempScratch,
            CacheCategory::StaleDownloads,
            CacheCategory::OrphanedSnapshots,
            CacheCategory::StagedOldPackages,
            CacheCategory::OldLogs,
        ];
        for category in ordered {
            let summary = report
                .categories
                .iter()
                .find(|entry| entry.category == category);
            let bytes = summary.map_or(0, |entry| entry.bytes);
            let files = summary.map_or(0, |entry| entry.file_count);
            let locked = summary.map_or(0, |entry| entry.skipped_locked_count);
            list = list.push(card_frame(
                palette,
                hrow(
                    10.0,
                    vec![
                        ui_medium(cache_category_label(category))
                            .size(sc(13.5, scale))
                            .into(),
                        space().width(Length::Fill).into(),
                        mono_badge(palette, format_bytes(bytes), BadgeTone::Accent, scale),
                        mono_badge(palette, format!("{files} files"), BadgeTone::Neutral, scale),
                        mono_badge(
                            palette,
                            format!("{locked} locked"),
                            if locked > 0 {
                                BadgeTone::Warn
                            } else {
                                BadgeTone::Neutral
                            },
                            scale,
                        ),
                    ],
                ),
            ));
        }

        if !cache.status_message.is_empty() {
            list = list.push(muted_text(palette, &cache.status_message, scale));
        }
        list.into()
    }
}
