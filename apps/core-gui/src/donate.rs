//! In-app Support & Donate panel for the native Ink-Violet desktop launcher.

use core_domain::{DonationWallet, support_info};
use iced::{
    Border, Color, Element, Length,
    widget::{Column, container},
};

use crate::{LauncherApp, LauncherMessage, UiLocale, format_rtl_isolated, parse_hex_color};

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
        let bg = parse_hex_color(&self.palette.surface_panel).unwrap_or(Color::BLACK);
        let border = parse_hex_color(&self.palette.border_subtle).unwrap_or(Color::WHITE);
        let fg = parse_hex_color(&self.palette.text_primary).unwrap_or(Color::WHITE);

        let heading = match self.locale {
            UiLocale::EnglishLtr => format!("Support & Donate ({} {})", info.project, info.version),
            UiLocale::PersianRtl => format_rtl_isolated("حمایت و دونیت:", info.version),
        };
        let thank_you = match self.locale {
            UiLocale::EnglishLtr => info.thank_you.to_owned(),
            UiLocale::PersianRtl => {
                "\u{200f}\u{2067}حمایت شما به توسعهٔ مستقل و نگهداری متن‌باز پروژه کمک می‌کند.\u{2069}"
                    .to_owned()
            }
        };

        let mut panel = Column::new()
            .spacing(8)
            .padding(16)
            .push(self.profile_text(heading))
            .push(self.profile_text(thank_you))
            .push(self.profile_text(render_support_link(
                self.locale,
                "Repository",
                "مخزن پروژه:",
                info.repository,
            )))
            .push(self.profile_text(render_support_link(
                self.locale,
                "Docs",
                "مستندات:",
                info.docs,
            )))
            .push(self.profile_text(render_support_link(
                self.locale,
                "Releases",
                "انتشارها:",
                info.releases,
            )))
            .push(self.profile_text(render_support_link(
                self.locale,
                "Issues",
                "گزارش خطا:",
                info.issues,
            )));

        for wallet in info.wallets {
            let copied = self.copied_wallet_network() == Some(wallet.network);
            let copy_label = copy_button_label(self.locale, wallet, copied);
            panel = panel
                .push(self.profile_text(render_wallet_line(self.locale, wallet)))
                .push(self.button(
                    copy_label,
                    LauncherMessage::CopyWalletAddress {
                        network: wallet.network.to_owned(),
                        address: wallet.address.to_owned(),
                    },
                    false,
                ));
        }

        container(panel)
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(bg.into()),
                text_color: Some(fg),
                border: Border {
                    color: border,
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..container::Style::default()
            })
            .into()
    }
}
