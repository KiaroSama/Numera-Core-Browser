//! In-app Support & Donate view displaying canonical project links and an 8-wallet card grid.

use core_domain::{DonationWallet, support_info};
use iced::{
    Element, Length,
    widget::{Column, container, row, space},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{
        badge_pill, card_frame, hrow, muted_text, section_header, styled_button, ui_text,
    },
    theme::{BadgeTone, ButtonVariant},
};

/// Format one wallet summary line.
pub fn render_wallet_line(wallet: &DonationWallet) -> String {
    format!(
        "{} ({}) | {}",
        wallet.currency, wallet.network, wallet.address
    )
}

/// Format the copy button label for one donation wallet.
pub fn copy_button_label(wallet: &DonationWallet, copied: bool) -> String {
    if copied {
        format!("Copied {}", wallet.network)
    } else {
        format!("Copy {}", wallet.network)
    }
}

/// Format the status line shown after copying a wallet address.
pub fn wallet_copied_status(wallet: &DonationWallet) -> String {
    format!(
        "Copied {} ({}) address to clipboard.",
        wallet.currency, wallet.network
    )
}

/// Format one project link row.
pub fn render_support_link(label: &str, url: &str) -> String {
    format!("{label}: {url}")
}

impl LauncherApp {
    pub(crate) fn donate_section(&self) -> Element<'_, LauncherMessage> {
        let info = support_info();
        let palette = self.palette();

        let links_card = card_frame(
            palette,
            Column::new()
                .spacing(6)
                .width(Length::Fill)
                .push(ui_text("Project Links").size(16))
                .push(muted_text(
                    palette,
                    render_support_link("Repository", info.repository),
                ))
                .push(muted_text(palette, render_support_link("Docs", info.docs)))
                .push(muted_text(
                    palette,
                    render_support_link("Releases", info.releases),
                ))
                .push(muted_text(
                    palette,
                    render_support_link("Issues", info.issues),
                )),
        );

        let mut grid = Column::new().spacing(12).width(Length::Fill);
        for chunk in info.wallets.chunks(2) {
            let mut pair = row![].spacing(12).width(Length::Fill);
            for wallet in chunk {
                pair = pair.push(self.wallet_card(wallet));
            }
            if chunk.len() == 1 {
                pair = pair.push(space().width(Length::FillPortion(1)));
            }
            grid = grid.push(pair);
        }

        Column::new()
            .spacing(16)
            .width(Length::Fill)
            .push(section_header(
                palette,
                format!("Support & Donate ({} {})", info.project, info.version),
                info.thank_you,
            ))
            .push(links_card)
            .push(grid)
            .into()
    }

    fn wallet_card(&self, wallet: &'static DonationWallet) -> Element<'_, LauncherMessage> {
        let palette = self.palette();
        let copied = self.copied_wallet_network() == Some(wallet.network);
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

        container(card_frame(
            palette,
            Column::new()
                .spacing(8)
                .width(Length::Fill)
                .push(hrow(
                    8.0,
                    vec![
                        ui_text(wallet.currency).size(14).into(),
                        badge_pill(palette, wallet.network, tone),
                        space().width(Length::Fill).into(),
                    ],
                ))
                .push(muted_text(palette, wallet.address))
                .push(styled_button(
                    palette,
                    copy_button_label(wallet, copied),
                    LauncherMessage::CopyWalletAddress {
                        network: wallet.network.to_owned(),
                        address: wallet.address.to_owned(),
                    },
                    variant,
                    false,
                )),
        ))
        .width(Length::FillPortion(1))
        .into()
    }
}
