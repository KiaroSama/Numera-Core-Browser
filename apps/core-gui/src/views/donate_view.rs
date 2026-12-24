//! In-app Support & Donate view displaying canonical project links and an 8-wallet card grid.

use core_domain::{DonationWallet, support_info};
use iced::{
    Element, Length,
    widget::{Column, container, row, space},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{
        badge_pill, card_frame, card_title, hrow, mono_text, muted_text, styled_button, ui_medium,
    },
    theme::{BadgeTone, ButtonVariant, InkVioletPalette},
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
    pub(crate) fn donate_section<'a>(
        &'a self,
        palette: &'a InkVioletPalette,
    ) -> Element<'a, LauncherMessage> {
        let info = support_info();

        let links_card = card_frame(
            palette,
            Column::new()
                .spacing(6)
                .width(Length::Fill)
                .push(card_title(format!(
                    "{} v{} Links",
                    info.project, info.version
                )))
                .push(muted_text(palette, info.thank_you))
                .push(mono_text(
                    palette,
                    render_support_link("Repository", info.repository),
                    11.5,
                ))
                .push(mono_text(
                    palette,
                    render_support_link("Docs", info.docs),
                    11.5,
                ))
                .push(mono_text(
                    palette,
                    render_support_link("Releases", info.releases),
                    11.5,
                ))
                .push(mono_text(
                    palette,
                    render_support_link("Issues", info.issues),
                    11.5,
                )),
        );

        let mut grid = Column::new().spacing(12).width(Length::Fill);
        for chunk in info.wallets.chunks(2) {
            let mut pair = row![].spacing(12).width(Length::Fill);
            for wallet in chunk {
                pair = pair.push(self.wallet_card(palette, wallet));
            }
            if chunk.len() == 1 {
                pair = pair.push(space().width(Length::FillPortion(1)));
            }
            grid = grid.push(pair);
        }

        Column::new()
            .spacing(16)
            .width(Length::Fill)
            .push(links_card)
            .push(grid)
            .into()
    }

    fn wallet_card<'a>(
        &'a self,
        palette: &'a InkVioletPalette,
        wallet: &'static DonationWallet,
    ) -> Element<'a, LauncherMessage> {
        let copied = self.copied_wallet_network() == Some(wallet.network);
        let tone = if copied {
            BadgeTone::Ok
        } else {
            BadgeTone::Accent
        };
        let variant = if copied {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Secondary
        };

        container(card_frame(
            palette,
            Column::new()
                .spacing(8)
                .width(Length::Fill)
                .push(hrow(
                    8.0,
                    vec![
                        ui_medium(wallet.currency).size(13.5).into(),
                        badge_pill(palette, wallet.network, tone),
                        space().width(Length::Fill).into(),
                    ],
                ))
                .push(mono_text(palette, wallet.address, 11.0))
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
