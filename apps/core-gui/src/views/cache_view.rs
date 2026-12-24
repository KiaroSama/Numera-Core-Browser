//! Storage & Cache view for lease-guarded inspection and safe cleanup.

use core_contracts::CacheCategory;
use iced::{
    Element, Length,
    widget::{Column, space},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{
        badge_pill, card_frame, empty_state_card, format_bytes, hrow, muted_text, section_header,
        styled_button, ui_text,
    },
    state::{FocusTarget, cache_category_label},
    theme::{BadgeTone, ButtonVariant},
};

impl LauncherApp {
    pub(crate) fn cache_view(&self) -> Element<'_, LauncherMessage> {
        let palette = self.palette();
        let cache = self.cache_panel();

        let header = section_header(
            palette,
            "Storage & Cache",
            "Inspect and reclaim disposable files without touching active profiles or leased sessions.",
        );

        let safety_card = card_frame(
            palette,
            hrow(
                10.0,
                vec![
                    badge_pill(palette, "Lease-protected", BadgeTone::Ok),
                    muted_text(
                        palette,
                        "Active profiles, cookies, credentials, history, and leased sessions are never touched.",
                    )
                    .width(Length::Fill)
                    .into(),
                    badge_pill(
                        palette,
                        format!("{} active leases", self.active_session_count()),
                        BadgeTone::Neutral,
                    ),
                ],
            ),
        );

        let actions = hrow(
            10.0,
            vec![
                styled_button(
                    palette,
                    "Scan Cache",
                    LauncherMessage::InspectCache,
                    ButtonVariant::Primary,
                    self.focused_target() == FocusTarget::InspectCache,
                ),
                styled_button(
                    palette,
                    "Preview (Dry Run)",
                    LauncherMessage::PurgeCache {
                        categories: None,
                        dry_run: true,
                    },
                    ButtonVariant::Secondary,
                    false,
                ),
                styled_button(
                    palette,
                    "Clean Cache",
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
            .spacing(14)
            .width(Length::Fill)
            .push(header)
            .push(safety_card)
            .push(actions);

        if let Some(purge) = &cache.last_purge {
            let title = if purge.dry_run {
                "Last preview (no files deleted)"
            } else {
                "Last cleanup summary"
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
                    .push(ui_text(title).size(14))
                    .push(muted_text(palette, detail)),
            ));
        }

        let Some(report) = &cache.report else {
            list = list.push(empty_state_card(
                palette,
                "No cache scan yet",
                "Run Scan Cache to inspect reclaimable space across Temp, Stale Downloads, Staged Updates, Old Versions, and Logs.",
            ));
            return list.into();
        };

        list = list.push(card_frame(
            palette,
            hrow(
                10.0,
                vec![
                    badge_pill(
                        palette,
                        format!("Total: {}", format_bytes(report.total_bytes)),
                        BadgeTone::Accent,
                    ),
                    badge_pill(
                        palette,
                        format!("{} files", report.file_count),
                        BadgeTone::Neutral,
                    ),
                    badge_pill(
                        palette,
                        format!("{} protected locked", report.skipped_locked_count),
                        if report.skipped_locked_count > 0 {
                            BadgeTone::Warn
                        } else {
                            BadgeTone::Ok
                        },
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
                        ui_text(cache_category_label(category)).size(14).into(),
                        space().width(Length::Fill).into(),
                        badge_pill(palette, format_bytes(bytes), BadgeTone::Accent),
                        badge_pill(palette, format!("{files} files"), BadgeTone::Neutral),
                        badge_pill(
                            palette,
                            format!("{locked} locked"),
                            if locked > 0 {
                                BadgeTone::Warn
                            } else {
                                BadgeTone::Neutral
                            },
                        ),
                    ],
                ),
            ));
        }

        if !cache.status_message.is_empty() {
            list = list.push(muted_text(palette, &cache.status_message));
        }
        list.into()
    }
}
