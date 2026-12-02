//! Shared Support & Donate metadata for Numera Core Browser.
//!
//! Single source of truth consumed by `core-cli` (`numera-core donate`) and
//! `core-gui` (Support & Donate panel), verified by unit test against `README.md`.

use std::fmt::Write as _;

use serde::Serialize;

/// One cryptocurrency donation address displayed in CLI and GUI surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DonationWallet {
    pub currency: &'static str,
    pub network: &'static str,
    pub address: &'static str,
}

/// Read-only project links and authorized donation wallets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SupportInfo {
    pub project: &'static str,
    pub version: &'static str,
    pub repository: &'static str,
    pub docs: &'static str,
    pub releases: &'static str,
    pub issues: &'static str,
    pub thank_you: &'static str,
    pub wallets: &'static [DonationWallet],
}

/// Canonical donation wallets synchronized with `README.md` (`## Donate`).
pub const DONATION_WALLETS: &[DonationWallet] = &[
    DonationWallet {
        currency: "Bitcoin (BTC)",
        network: "Bitcoin",
        address: "bc1qmth5m03pu5hujw5xw5jmywam3jj3sqwqupesdt",
    },
    DonationWallet {
        currency: "USDT, BNB, USDC, etc.",
        network: "BEP20",
        address: "0x0Bd0BA443a8B9cf15922bf7f0Bb0a4b495fD06Ef",
    },
    DonationWallet {
        currency: "USDT, TRX, USDC, etc.",
        network: "TRC20",
        address: "TWBA3xFTqgZAeAYMxqo85xWnzvty3DcAhw",
    },
    DonationWallet {
        currency: "Ethereum (ETH)",
        network: "ERC20",
        address: "0x0Bd0BA443a8B9cf15922bf7f0Bb0a4b495fD06Ef",
    },
    DonationWallet {
        currency: "TON",
        network: "TON",
        address: "UQCN8Umo_OfOWqImZetQsrNStPcmLkMAKajFyiCOhso23NDb",
    },
    DonationWallet {
        currency: "Litecoin (LTC)",
        network: "LTC",
        address: "ltc1qntqnnrunadurnw4cshv3qgspywrueyyeyngwuy",
    },
    DonationWallet {
        currency: "Solana (SOL)",
        network: "Solana",
        address: "7B2wkczUjmkDhETwQuknBL8sUsbuV7nErxc317TmQuwR",
    },
    DonationWallet {
        currency: "Polygon (POL)",
        network: "Polygon",
        address: "0x0Bd0BA443a8B9cf15922bf7f0Bb0a4b495fD06Ef",
    },
];

/// Return the canonical Support & Donate metadata for this build.
pub fn support_info() -> SupportInfo {
    SupportInfo {
        project: "Numera Core Browser",
        version: env!("CARGO_PKG_VERSION"),
        repository: "https://github.com/KiaroSama/Numera-Core-Browser",
        docs: "https://github.com/KiaroSama/Numera-Core-Browser#readme",
        releases: "https://github.com/KiaroSama/Numera-Core-Browser/releases",
        issues: "https://github.com/KiaroSama/Numera-Core-Browser/issues",
        thank_you: "Thank you for supporting Numera Core Browser. Donations help fund independent browser engineering and open-source maintenance.",
        wallets: DONATION_WALLETS,
    }
}

/// Render human-readable offline plain-text Support & Donate output.
pub fn format_support_text(info: &SupportInfo) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{} {}", info.project, info.version);
    let _ = writeln!(out, "{}", info.thank_you);
    let _ = writeln!(out);
    let _ = writeln!(out, "Project links:");
    let _ = writeln!(out, "  Repository: {}", info.repository);
    let _ = writeln!(out, "  Docs:       {}", info.docs);
    let _ = writeln!(out, "  Releases:   {}", info.releases);
    let _ = writeln!(out, "  Issues:     {}", info.issues);
    let _ = writeln!(out);
    let _ = writeln!(out, "Donate:");
    for wallet in info.wallets {
        let _ = writeln!(
            out,
            "  {:<22} | {:<7} | {}",
            wallet.currency, wallet.network, wallet.address
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn support_wallets_match_readme_table() -> Result<(), Box<dyn std::error::Error>> {
        let readme = include_str!("../../../README.md");
        let donate_section = readme
            .split("## Donate")
            .nth(1)
            .ok_or("README.md is missing the ## Donate section")?;
        let mut parsed = Vec::new();
        for line in donate_section.lines() {
            let trimmed = line.trim();
            if !trimmed.starts_with('|')
                || trimmed.starts_with("| Currency")
                || trimmed.contains("---")
            {
                continue;
            }
            let cells: Vec<&str> = trimmed
                .trim_matches('|')
                .split('|')
                .map(str::trim)
                .collect();
            if cells.len() == 3 {
                parsed.push((cells[0], cells[1], cells[2].trim_matches('`')));
            }
        }
        let info = support_info();
        assert_eq!(info.wallets.len(), 8);
        assert_eq!(parsed.len(), info.wallets.len());
        for (expected, wallet) in parsed.iter().zip(info.wallets.iter()) {
            assert_eq!(*expected, (wallet.currency, wallet.network, wallet.address));
        }
        Ok(())
    }

    #[test]
    fn support_text_includes_links_and_all_wallets() {
        let info = support_info();
        let text = format_support_text(&info);
        assert!(text.contains(info.project));
        assert!(text.contains(info.repository));
        assert!(text.contains(info.releases));
        assert!(text.contains(info.issues));
        for wallet in info.wallets {
            assert!(text.contains(wallet.network));
            assert!(text.contains(wallet.address));
        }
    }
}
