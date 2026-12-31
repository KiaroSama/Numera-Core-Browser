//! Pure-Rust formatting and support-link helpers shared between tests and Tauri v2 views.

use core_domain::DonationWallet;

/// Format byte sizes in IEC units (`B`, `KiB`, `MiB`, `GiB`).
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    let value = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if value < MIB {
        format!("{:.1} KiB", value / KIB)
    } else if value < MIB * KIB {
        format!("{:.1} MiB", value / MIB)
    } else {
        format!("{:.2} GiB", value / (MIB * KIB))
    }
}

/// Format a donation wallet row for text summaries and parity checks.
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
