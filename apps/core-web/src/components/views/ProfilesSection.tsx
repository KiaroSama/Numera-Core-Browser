"use client";

import { useState } from "react";
import { Play, Plus, Square, Trash2 } from "lucide-react";
import { useApp } from "@/lib/store";
import type { EngineFamily, WebsiteAppearance } from "@/lib/types";
import { truncateMiddle } from "@/lib/utils";

export function ProfilesSection() {
  const { state, createProfile, startProfile, stopProfile, deleteProfile, setWebsiteAppearance } =
    useApp();
  const [name, setName] = useState("");
  const [engine, setEngine] = useState<EngineFamily>("chromium");
  const [confirmDelete, setConfirmDelete] = useState<{ id: string; name: string } | null>(null);

  const onCreate = () => {
    const trimmed = name.trim();
    if (!trimmed) {
      return;
    }
    createProfile(trimmed, engine);
    setName("");
  };

  return (
    <section className="rounded-xl border border-line bg-panel p-5">
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-[15px] font-semibold text-ink">Profiles</h2>
          <p className="mt-0.5 text-xs text-ink-secondary">
            Isolated local browser profiles with separate storage and identity seeds.
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <input
            value={name}
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                onCreate();
              }
            }}
            placeholder="Profile name"
            aria-label="New profile name"
            className="h-8 w-44 rounded-lg border border-control bg-card px-2.5 text-xs text-ink placeholder:text-ink-muted focus:border-accent focus:outline-none"
          />
          <select
            value={engine}
            onChange={(e) => setEngine(e.target.value as EngineFamily)}
            aria-label="Engine family"
            className="h-8 rounded-lg border border-control bg-card px-2 text-xs text-ink"
          >
            <option value="chromium">Numera Chromium</option>
            <option value="firefox">Numera Firefox</option>
          </select>
          <button
            type="button"
            onClick={onCreate}
            className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg bg-accent px-3 text-xs font-medium text-white transition-colors hover:bg-accent-hover"
          >
            <Plus className="h-3.5 w-3.5" />
            <span>Create profile</span>
          </button>
        </div>
      </div>

      {state.profiles.length === 0 ? (
        <div className="rounded-lg border border-dashed border-line bg-card px-4 py-8 text-center text-xs text-ink-muted">
          No profiles created yet. Launch an engine directly above or create an isolated profile.
        </div>
      ) : (
        <div className="overflow-x-auto">
          <table className="w-full text-left text-xs">
            <thead>
              <tr className="border-b border-line-subtle text-[11px] font-medium text-ink-muted">
                <th className="py-2 pr-3">Name</th>
                <th className="py-2 pr-3">Engine</th>
                <th className="py-2 pr-3">Seed</th>
                <th className="py-2 pr-3">Website theme</th>
                <th className="py-2 text-right">Actions</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-line-subtle">
              {state.profiles.map((p) => (
                <tr key={p.profile_id} className="hover:bg-hover/60">
                  <td className="py-2.5 pr-3 font-medium text-ink">{p.display_name}</td>
                  <td className="py-2.5 pr-3 text-ink-secondary">
                    {p.engine_family === "chromium" ? "Numera Chromium" : "Numera Firefox"}
                  </td>
                  <td className="py-2.5 pr-3 font-mono text-[11px] text-ink-muted">
                    {truncateMiddle(p.identity_seed_commitment || p.profile_id)}
                  </td>
                  <td className="py-2.5 pr-3">
                    <select
                      aria-label={`Website theme for ${p.display_name}`}
                      value={p.website_appearance}
                      onChange={(e) =>
                        setWebsiteAppearance(p.profile_id, e.target.value as WebsiteAppearance)
                      }
                      className="h-7 rounded border border-control bg-card px-1.5 text-[11px] text-ink"
                    >
                      <option value="follow_profile_default">Default</option>
                      <option value="light">Light</option>
                      <option value="dark">Dark</option>
                    </select>
                  </td>
                  <td className="py-2.5 text-right">
                    <div className="inline-flex items-center gap-1.5">
                      {p.active_session ? (
                        <button
                          type="button"
                          onClick={() => stopProfile(p.profile_id)}
                          className="inline-flex h-7 cursor-pointer items-center gap-1 rounded border border-line bg-card px-2.5 text-[11px] font-medium text-ink hover:bg-hover"
                        >
                          <Square className="h-3 w-3" />
                          <span>Stop</span>
                        </button>
                      ) : (
                        <button
                          type="button"
                          onClick={() => startProfile(p.profile_id)}
                          className="inline-flex h-7 cursor-pointer items-center gap-1 rounded bg-accent px-2.5 text-[11px] font-medium text-white hover:bg-accent-hover"
                        >
                          <Play className="h-3 w-3" />
                          <span>Start</span>
                        </button>
                      )}
                      <button
                        type="button"
                        aria-label={`Delete ${p.display_name}`}
                        onClick={() => setConfirmDelete({ id: p.profile_id, name: p.display_name })}
                        className="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded border border-line bg-card text-ink-secondary hover:border-danger/50 hover:text-danger"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      {confirmDelete && (
        <div
          role="alertdialog"
          aria-modal="true"
          aria-label="Delete profile confirmation"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4"
        >
          <div className="w-full max-w-sm rounded-xl border border-line bg-panel p-5 shadow-[var(--menu-shadow)]">
            <h3 className="text-sm font-semibold text-ink">Delete {confirmDelete.name}?</h3>
            <p className="mt-1.5 text-xs text-ink-secondary">
              This removes the profile entry and its local browser session data.
            </p>
            <div className="mt-4 flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setConfirmDelete(null)}
                className="h-8 cursor-pointer rounded-lg border border-line bg-card px-3 text-xs font-medium text-ink hover:bg-hover"
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={() => {
                  deleteProfile(confirmDelete.id);
                  setConfirmDelete(null);
                }}
                className="h-8 cursor-pointer rounded-lg bg-danger px-3 text-xs font-medium text-white hover:opacity-90"
              >
                Delete profile
              </button>
            </div>
          </div>
        </div>
      )}
    </section>
  );
}
