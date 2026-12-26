//! In-app Support & Donate view with clickable allowlisted links and 8-wallet card grid.

use core_domain::{DonationWallet, support_info};
use iced::{
    Element, Length,
    widget::{Column, container, row, space, tooltip},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{
        badge_pill, card_frame, card_title, hrow, link_button, mono_text, muted_text, sc,
        styled_button, ui_medium, with_tooltip,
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
        scale: f32,
    ) -> Element<'a, LauncherMessage> {
        let info = support_info();

        let links_card = card_frame(
            palette,
            Column::new()
                .spacing(6)
                .width(Length::Fill)
                .push(card_title(
                    format!("{} v{} Links", info.project, info.version),
                    scale,
                ))
                .push(muted_text(palette, info.thank_you, scale))
                .push(link_button(palette, "Repository", info.repository, scale))
                .push(link_button(palette, "Docs", info.docs, scale))
                .push(link_button(palette, "Releases", info.releases, scale))
                .push(link_button(palette, "Issues", info.issues, scale)),
        );

        let mut grid = Column::new().spacing(12).width(Length::Fill);
        for chunk in info.wallets.chunks(2) {
            let mut pair = row![].spacing(12).width(Length::Fill);
            for wallet in chunk {
                pair = pair.push(self.wallet_card(palette, wallet, scale));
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
        scale: f32,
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
        let copy_btn = with_tooltip(
            palette,
            styled_button(
                palette,
                copy_button_label(wallet, copied),
                LauncherMessage::CopyWalletAddress {
                    network: wallet.network.to_owned(),
                    address: wallet.address.to_owned(),
                },
                variant,
                false,
                scale,
            ),
            format!("Copy {} address", wallet.network),
            tooltip::Position::Top,
        );

        container(card_frame(
            palette,
            Column::new()
                .spacing(9)
                .width(Length::Fill)
                .push(hrow(
                    8.0,
                    vec![
                        ui_medium(wallet.currency).size(sc(13.5, scale)).into(),
                        badge_pill(palette, wallet.network, tone, scale),
                        space().width(Length::Fill).into(),
                    ],
                ))
                .push(mono_text(palette, wallet.address, sc(11.5, scale)))
                .push(copy_btn),
        ))
        .width(Length::FillPortion(1))
        .into()
    }
}
