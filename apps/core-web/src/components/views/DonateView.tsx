"use client";

import { useState } from "react";
import { Check, Copy, ExternalLink } from "lucide-react";
import { useApp } from "@/lib/store";

export function DonateView() {
  const { state, openExternalUrl, pushToast } = useApp();
  const [copiedIdx, setCopiedIdx] = useState<number | null>(null);
  const s = state.support;

  const links = [
    { label: "Repository", url: s.repository_url },
    { label: "Releases", url: s.releases_url },
    { label: "Report an issue", url: s.issues_url },
    { label: "Documentation", url: s.docs_url },
  ];

  const copyWallet = async (idx: number, address: string) => {
    try {
      await navigator.clipboard.writeText(address);
      setCopiedIdx(idx);
      pushToast("Wallet address copied.");
      window.setTimeout(() => setCopiedIdx(null), 1800);
    } catch {
      pushToast("Clipboard access unavailable.", "error");
    }
  };

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-lg font-semibold text-ink">Support & Donate</h1>
          <p className="mt-0.5 text-xs text-ink-secondary">
            Numera Core Browser v{s.version} · Independent open-source release.
          </p>
        </div>
      </div>

      <section className="flex flex-wrap gap-2">
        {links.map((link) => (
          <button
            key={link.label}
            type="button"
            onClick={() => openExternalUrl(link.url)}
            className="inline-flex h-9 cursor-pointer items-center gap-2 rounded-lg border border-line bg-panel px-3.5 text-xs font-medium text-ink transition-colors hover:bg-hover"
          >
            <span>{link.label}</span>
            <ExternalLink className="h-3.5 w-3.5 text-ink-muted" />
          </button>
        ))}
      </section>

      <section className="rounded-xl border border-line bg-panel p-5">
        <h2 className="mb-3 text-sm font-semibold text-ink">Donation addresses</h2>
        {s.wallets.length === 0 ? (
          <p className="text-xs text-ink-muted">Wallet list loads from the local core runtime.</p>
        ) : (
          <div className="grid grid-cols-1 gap-2.5 md:grid-cols-2">
            {s.wallets.map((w, idx) => (
              <div
                key={`${w.asset}-${w.network}`}
                className="flex items-center justify-between gap-3 rounded-lg border border-line-subtle bg-elev px-3 py-2.5"
              >
                <div className="min-w-0">
                  <div className="text-xs font-semibold text-ink">
                    {w.asset} <span className="font-normal text-ink-muted">({w.network})</span>
                  </div>
                  <div className="mt-0.5 truncate font-mono text-[11px] text-ink-secondary">
                    {w.address}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => void copyWallet(idx, w.address)}
                  className="inline-flex h-7 shrink-0 cursor-pointer items-center gap-1 rounded border border-line bg-card px-2 text-[11px] font-medium text-ink hover:bg-hover"
                >
                  {copiedIdx === idx ? (
                    <>
                      <Check className="h-3 w-3 text-ok" />
                      <span>Copied</span>
                    </>
                  ) : (
                    <>
                      <Copy className="h-3 w-3" />
                      <span>Copy</span>
                    </>
                  )}
                </button>
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
}
