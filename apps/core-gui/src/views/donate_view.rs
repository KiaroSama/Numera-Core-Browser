//! In-app Support & Donate view for the native Ink-Violet desktop launcher.

use core_domain::{DonationWallet, support_info};
use iced::{
    Element, Length,
    widget::{Column, space},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{
        card_frame, dir_align, dir_row, muted_text, section_header, styled_button, tech_badge,
        tech_text, ui_text,
    },
    state::{UiLocale, format_rtl_isolated, translate},
    theme::{BadgeTone, ButtonVariant},
};

/// Format one wallet line with proper bidi isolation when rendering in Persian RTL.
pub fn render_wallet_line(locale: UiLocale, wallet: &DonationWallet) -> String {
    match locale {
        UiLocale::EnglishLtr => format!(
            "{} ({}) | {}",
            wallet.currency, wallet.network, wallet.address
        ),
        UiLocale::PersianRtl => format_rtl_isolated(
            &format!("کیف‌پول {} ({}):", wallet.currency, wallet.network),
            wallet.address,
        ),
    }
}

/// Format the localized copy button label for one donation wallet.
pub fn copy_button_label(locale: UiLocale, wallet: &DonationWallet, copied: bool) -> String {
    match (locale, copied) {
        (UiLocale::EnglishLtr, false) => format!("Copy {}", wallet.network),
        (UiLocale::EnglishLtr, true) => format!("Copied {}", wallet.network),
        (UiLocale::PersianRtl, false) => {
            format!(
                "\u{200f}\u{2067}کپی آدرس \u{2066}{}\u{2069}\u{2069}",
                wallet.network
            )
        }
        (UiLocale::PersianRtl, true) => {
            format!(
                "\u{200f}\u{2067}آدرس \u{2066}{}\u{2069} کپی شد\u{2069}",
                wallet.network
            )
        }
    }
}

/// Format the localized status line shown after a wallet address copy action.
pub fn wallet_copied_status(locale: UiLocale, wallet: &DonationWallet) -> String {
    match locale {
        UiLocale::EnglishLtr => {
            format!(
                "Copied {} ({}) address to clipboard.",
                wallet.currency, wallet.network
            )
        }
        UiLocale::PersianRtl => format_rtl_isolated("آدرس کیف‌پول در حافظه کپی شد:", wallet.address),
    }
}

/// Format one project link row with bidi isolation in Persian RTL.
pub fn render_support_link(locale: UiLocale, label_en: &str, label_fa: &str, url: &str) -> String {
    match locale {
        UiLocale::EnglishLtr => format!("{label_en}: {url}"),
        UiLocale::PersianRtl => format_rtl_isolated(label_fa, url),
    }
}

impl LauncherApp {
    pub(crate) fn donate_section(&self) -> Element<'_, LauncherMessage> {
        let info = support_info();
        let locale = self.locale();
        let palette = self.palette();
        let align = dir_align(locale);

        let heading = match locale {
            UiLocale::EnglishLtr => format!("Support & Donate ({} {})", info.project, info.version),
            UiLocale::PersianRtl => format_rtl_isolated("حمایت و دونیت:", info.version),
        };
        let thank_you = match locale {
            UiLocale::EnglishLtr => info.thank_you.to_owned(),
            UiLocale::PersianRtl => {
                "\u{200f}\u{2067}حمایت شما به توسعهٔ مستقل و نگهداری متن‌باز پروژه کمک می‌کند.\u{2069}"
                    .to_owned()
            }
        };

        let links_card = card_frame(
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
                            "Project links",
                            "\u{200f}\u{2067}پیوندهای پروژه\u{2069}",
                        ),
                    )
                    .size(16),
                )
                .push(
                    ui_text(
                        locale,
                        render_support_link(locale, "Repository", "مخزن پروژه:", info.repository),
                    )
                    .size(13),
                )
                .push(
                    ui_text(
                        locale,
                        render_support_link(locale, "Docs", "مستندات:", info.docs),
                    )
                    .size(13),
                )
                .push(
                    ui_text(
                        locale,
                        render_support_link(locale, "Releases", "انتشارها:", info.releases),
                    )
                    .size(13),
                )
                .push(
                    ui_text(
                        locale,
                        render_support_link(locale, "Issues", "گزارش خطا:", info.issues),
                    )
                    .size(13),
                ),
        );

        let mut wallets_col = Column::new().spacing(10).width(Length::Fill);
        for wallet in info.wallets {
            let copied = self.copied_wallet_network() == Some(wallet.network);
            let copy_label = copy_button_label(locale, wallet, copied);
            let tone = if copied {
                BadgeTone::Ok
            } else {
                BadgeTone::Accent
            };
            let variant = if copied {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Primary
            };
            let header = dir_row(
                locale,
                8.0,
                vec![
                    ui_text(locale, wallet.currency).size(15).into(),
                    tech_badge(palette, wallet.network, tone),
                    space().width(Length::Fill).into(),
                    styled_button(
                        palette,
                        locale,
                        copy_label,
                        LauncherMessage::CopyWalletAddress {
                            network: wallet.network.to_owned(),
                            address: wallet.address.to_owned(),
                        },
                        variant,
                        false,
                    ),
                ],
            );
            let card = card_frame(
                palette,
                Column::new()
                    .spacing(6)
                    .align_x(align)
                    .width(Length::Fill)
                    .push(header)
                    .push(muted_text(
                        palette,
                        locale,
                        render_wallet_line(locale, wallet),
                    ))
                    .push(tech_text(wallet.address)),
            );
            wallets_col = wallets_col.push(card);
        }

        Column::new()
            .spacing(16)
            .width(Length::Fill)
            .push(section_header(palette, locale, heading, thank_you))
            .push(links_card)
            .push(wallets_col)
            .into()
    }
}
