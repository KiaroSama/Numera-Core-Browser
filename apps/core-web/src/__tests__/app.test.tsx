import { afterEach, describe, expect, it, vi } from "vitest";
import { act, render, screen, fireEvent, waitFor } from "@testing-library/react";
import { AppProvider, useApp } from "@/lib/store";
import HomePage from "@/app/page";
import { ProfilesSection } from "@/components/views/ProfilesSection";
import { FALLBACK_SNAPSHOT } from "@/lib/fallback";
import type { AppSnapshot } from "@/lib/types";
import {
  applyFontScaleDom,
  applyThemeDom,
  applyThemeWithSweep,
  clampFontScale,
  resolveThemeMode,
} from "@/lib/theme";
import { formatBytes, truncateMiddle } from "@/lib/utils";
import { isTauriRuntime } from "@/lib/tauri";

type InvokeArgs = Record<string, string | number | boolean | null | undefined>;

const invokeMock = vi.fn();
const listenMock = vi.fn().mockResolvedValue(() => {});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: Array<unknown>) => invokeMock(...args),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: (...args: Array<unknown>) => listenMock(...args),
}));

function BadConsumer() {
  useApp();
  return null;
}

afterEach(() => {
  invokeMock.mockReset();
  listenMock.mockReset();
  listenMock.mockResolvedValue(() => {});
  delete (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  vi.useRealTimers();
  vi.restoreAllMocks();
});

function buildRichSnapshot(overrides?: Partial<AppSnapshot>): AppSnapshot {
  return {
    ...FALLBACK_SNAPSHOT,
    profiles: [
      {
        profile_id: "11111111-1111-4111-8111-111111111111",
        display_name: "Alpha Profile",
        engine_family: "chromium",
        device_preset_id: "desktop-windows-1080p",
        data_dir: String.raw`C:\Profiles\alpha`,
        website_appearance: "follow_profile_default",
        identity_seed_commitment: "abcdef0123456789abcdef0123456789",
        active_session: false,
      },
      {
        profile_id: "22222222-2222-4222-8222-222222222222",
        display_name: "Beta Firefox",
        engine_family: "firefox",
        device_preset_id: "desktop-macos-1440p",
        data_dir: String.raw`C:\Profiles\beta`,
        website_appearance: "dark",
        identity_seed_commitment: "",
        active_session: true,
      },
    ],
    cache: {
      inspected: true,
      total_bytes: 5_242_880,
      file_count: 14,
      skipped_locked_count: 2,
      categories: [
        {
          category: "TempScratch",
          label: "Temp",
          bytes: 3_145_728,
          file_count: 9,
          skipped_locked_count: 2,
        },
        {
          category: "OldLogs",
          label: "Logs",
          bytes: 2_097_152,
          file_count: 5,
          skipped_locked_count: 0,
        },
      ],
    },
    support: {
      ...FALLBACK_SNAPSHOT.support,
      wallets: [
        {
          asset: "Bitcoin",
          network: "BTC",
          address: "bc1qexampleaddress000000000000000000",
        },
      ],
    },
    status_message: "Ready",
    ...overrides,
  };
}

describe("core-web utilities & theme helpers", () => {
  it("formats byte sizes and truncates strings cleanly", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(-5)).toBe("0 B");
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(5 * 1024 * 1024)).toBe("5.0 MB");
    expect(formatBytes(3 * 1024 * 1024 * 1024)).toBe("3.0 GB");
    expect(truncateMiddle("short")).toBe("short");
    expect(truncateMiddle("0123456789abcdef0123456789abcdef")).toBe("01234567…abcdef");
  });

  it("clamps font scale, applies DOM theme/sweep, and detects Tauri runtime", () => {
    expect(clampFontScale(0.5)).toBe(0.85);
    expect(clampFontScale(2.0)).toBe(1.3);
    expect(clampFontScale(1.05)).toBe(1.05);
    expect(resolveThemeMode("dark")).toBe("dark");
    expect(resolveThemeMode("light")).toBe("light");
    expect(resolveThemeMode("system")).toMatch(/^(dark|light)$/);
    expect(isTauriRuntime()).toBe(false);

    applyThemeDom("light");
    expect(document.documentElement.getAttribute("data-theme")).toBe("light");
    applyThemeWithSweep("dark", "light");
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
    applyFontScaleDom(1.1);
    expect(document.documentElement.style.fontSize).toBe("15px");
  });

  it("throws when useApp is called outside AppProvider", () => {
    const spy = vi.spyOn(console, "error").mockImplementation(() => {});
    expect(() => render(<BadConsumer />)).toThrow("useApp must be used inside AppProvider");
    spy.mockRestore();
  });
});

describe("Numera Core Browser shell & all 5 views", () => {
  it("renders RuntimeView, handles engine launch preview, and dismisses toast", async () => {
    render(
      <AppProvider>
        <HomePage />
      </AppProvider>,
    );
    expect(screen.getByText("Launch Numera Chromium")).toBeInTheDocument();
    expect(screen.getByText("Launch Numera Firefox")).toBeInTheDocument();
    expect(screen.getByText("v0.9.2")).toBeInTheDocument();
    expect(screen.getByText("Website theme isolated")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Launch Numera Chromium" }));
    expect(await screen.findByText(/Numera Chromium launch simulated/i)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Dismiss notification" }));
  });

  it("switches OS tabs, toggles orientation, selects preset, and copies JSON", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.assign(navigator, { clipboard: { writeText } });

    render(
      <AppProvider>
        <HomePage />
      </AppProvider>,
    );
    fireEvent.click(screen.getByRole("tab", { name: "iPhone (iOS)" }));
    expect(screen.getByText("iPhone 16 Pro")).toBeInTheDocument();
    expect(screen.getByText(/Apple A18 Pro GPU/)).toBeInTheDocument();
    expect(screen.queryByText(/TestingOnly · Non-Safari/i)).not.toBeInTheDocument();

    const orientationSwitch = screen.getByRole("switch");
    expect(orientationSwitch).toHaveAttribute("aria-checked", "true");
    fireEvent.click(orientationSwitch);
    expect(orientationSwitch).toHaveAttribute("aria-checked", "false");

    fireEvent.click(screen.getByRole("button", { name: "iPhone 16 Pro" }));

    fireEvent.click(screen.getByRole("button", { name: "Copy JSON" }));
    expect(writeText).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole("tab", { name: "macOS" }));
    expect(screen.getByText("macOS Desktop 1440p")).toBeInTheDocument();
    expect(screen.getAllByText(/Apple M3/).length).toBeGreaterThanOrEqual(2);
    expect(screen.queryByText(/OS persona \(desktop engine\)/i)).not.toBeInTheDocument();
  });

  it("exercises ProfilesSection create input, empty guard, and Enter submit", () => {
    render(
      <AppProvider>
        <ProfilesSection />
      </AppProvider>,
    );
    const input = screen.getByLabelText("New profile name");
    fireEvent.click(screen.getByRole("button", { name: "Create profile" }));
    expect(input).toHaveValue("");

    fireEvent.change(input, { target: { value: "QA Profile" } });
    fireEvent.change(screen.getByLabelText("Engine family"), { target: { value: "firefox" } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(input).toHaveValue("");
  });

  it("navigates across all 5 views, dialogs, diagnostics copy, and command palette", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.assign(navigator, { clipboard: { writeText } });

    render(
      <AppProvider>
        <HomePage />
      </AppProvider>,
    );
    fireEvent.click(screen.getByRole("button", { name: "Engines & Updates" }));
    expect(await screen.findByText("TUF v1.0.37")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Open Releases" }));

    fireEvent.click(screen.getByRole("button", { name: "Storage & Cache" }));
    expect(await screen.findByText(/Total reclaimable:/i)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Preview cleanup" }));
    fireEvent.click(screen.getByRole("button", { name: "Clean cache" }));
    expect(
      screen.getByRole("alertdialog", { name: "Clean cache confirmation" }),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Clean cache" }));
    fireEvent.click(screen.getByRole("button", { name: "Delete cached files" }));
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Diagnostics" }));
    expect(await screen.findByText("Windows x64 (JS: Win32)")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Copy summary" }));
    expect(writeText).toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Support & Donate" }));
    expect(await screen.findByText("Donation addresses")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Repository" }));

    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    expect(screen.getByRole("dialog", { name: "Command palette" })).toBeInTheDocument();
    const search = screen.getByPlaceholderText("Search views, engines, or actions");
    fireEvent.keyDown(search, { key: "ArrowDown" });
    fireEvent.keyDown(search, { key: "ArrowUp" });
    fireEvent.change(search, { target: { value: "zzzz-no-match" } });
    expect(screen.getByText("No matching commands.")).toBeInTheDocument();
    fireEvent.change(search, { target: { value: "Toggle Dark" } });
    fireEvent.keyDown(search, { key: "Enter" });
    expect(screen.queryByRole("dialog", { name: "Command palette" })).not.toBeInTheDocument();

    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    const search2 = screen.getByPlaceholderText("Search views, engines, or actions");
    fireEvent.keyDown(search2, { key: "Escape" });
    expect(screen.queryByRole("dialog", { name: "Command palette" })).not.toBeInTheDocument();
  });

  it("handles theme toggle, titlebar controls, sidebar collapse, and font scale shortcuts", () => {
    render(
      <AppProvider>
        <HomePage />
      </AppProvider>,
    );
    fireEvent.click(screen.getByRole("button", { name: "Minimize window" }));
    fireEvent.click(screen.getByRole("button", { name: "Maximize or restore window" }));
    fireEvent.click(screen.getByRole("button", { name: "Close window" }));

    fireEvent.click(screen.getByRole("button", { name: /Switch to (light|dark) theme/i }));
    expect(document.documentElement.getAttribute("data-theme")).toMatch(/^(dark|light)$/);

    fireEvent.keyDown(window, { key: "b", ctrlKey: true });
    expect(screen.queryByText("Website theme isolated")).not.toBeInTheDocument();

    fireEvent.keyDown(window, { key: "=", ctrlKey: true });
    expect(screen.getByRole("button", { name: "Reset text size" })).toHaveTextContent("105%");
    fireEvent.keyDown(window, { key: "-", ctrlKey: true });
    expect(screen.getByRole("button", { name: "Reset text size" })).toHaveTextContent("100%");
    fireEvent.keyDown(window, { key: "=", ctrlKey: true });
    fireEvent.keyDown(window, { key: "0", ctrlKey: true });
    expect(screen.getByRole("button", { name: "Reset text size" })).toHaveTextContent("100%");
  });

  it("reports unknown cache amounts before inspection rather than claiming an empty cache", async () => {
    render(
      <AppProvider>
        <HomePage />
      </AppProvider>,
    );
    fireEvent.click(screen.getByRole("button", { name: "Storage & Cache" }));
    expect(
      await screen.findByText("Cache contents are not currently verified. Refresh to inspect."),
    ).toBeInTheDocument();
    expect(screen.queryByText("No cached scratch files found.")).not.toBeInTheDocument();
    expect(screen.getByText(/^Total reclaimable:/)).toHaveTextContent("Unknown");
    fireEvent.click(screen.getByRole("button", { name: "Clean cache" }));
    const dialog = screen.getByRole("alertdialog");
    expect(dialog).toHaveTextContent("The reclaimable amount is unknown.");
    expect(dialog).not.toHaveTextContent("0 B");
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  });

  it("keeps accepted cleanup visible but marks a failed follow-up scan unknown until refreshed", async () => {
    (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = {};
    const known = buildRichSnapshot({ view: "cache", daemon_connected: true });
    const empty = {
      inspected: true,
      total_bytes: 0,
      file_count: 0,
      skipped_locked_count: 0,
      categories: [],
    };
    const status =
      "Removed 5.0 MiB of cached files. Remaining cache could not be inspected; refresh to verify.";
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "reveal_window") {
        return undefined;
      }
      if (cmd === "purge_cache") {
        return { ...known, cache: { ...empty, inspected: false }, status_message: status };
      }
      if (cmd === "inspect_cache") {
        return { ...known, cache: empty };
      }
      return known;
    });
    render(
      <AppProvider>
        <HomePage />
      </AppProvider>,
    );
    expect(await screen.findByText(/2 active files protected/i)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Clean cache" }));
    expect(screen.getByRole("alertdialog")).toHaveTextContent("Removes 5.0 MB");
    fireEvent.click(screen.getByRole("button", { name: "Delete cached files" }));
    expect(await screen.findByText(status)).toBeInTheDocument();
    expect(
      screen.getByText("Cache contents are not currently verified. Refresh to inspect."),
    ).toBeInTheDocument();
    expect(screen.queryByText("No cached scratch files found.")).not.toBeInTheDocument();
    expect(invokeMock.mock.calls.filter(([cmd]) => cmd === "purge_cache")).toEqual([
      ["purge_cache", { dryRun: false }],
    ]);
    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    expect(await screen.findByText("No cached scratch files found.")).toBeInTheDocument();
    expect(screen.getByText(/^Total reclaimable:/)).toHaveTextContent("0 B");
    fireEvent.click(screen.getByRole("button", { name: "Clean cache" }));
    expect(screen.getByRole("alertdialog")).toHaveTextContent("Removes 0 B");
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  });

  it("drives Tauri IPC across profiles, cache, updates, diagnostics, and donate", async () => {
    (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = {};
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.assign(navigator, { clipboard: { writeText } });

    const snap = buildRichSnapshot({ resolved_theme: "light", theme_mode: "light" });
    invokeMock.mockImplementation(async (cmd: string, args?: InvokeArgs) => {
      if (cmd === "reveal_window" || cmd === "open_external_url" || cmd === "window_minimize") {
        return undefined;
      }
      if (cmd === "window_toggle_maximize") {
        return false;
      }
      if (cmd === "switch_view" && typeof args?.view === "string") {
        return { ...snap, view: args.view };
      }
      if (cmd === "set_theme_mode") {
        return { ...snap, theme_mode: "dark", resolved_theme: "dark" };
      }
      if (cmd === "set_font_scale") {
        return { ...snap, font_scale: Number(args?.scale ?? 1) };
      }
      if (cmd === "select_os_family") {
        return { ...snap, selected_os: String(args?.os ?? "windows") };
      }
      if (cmd === "select_preset") {
        return { ...snap, selected_preset_id: String(args?.presetId ?? "iphone-15-sim") };
      }
      return { ...snap, status_message: `${cmd} ok` };
    });

    render(
      <AppProvider>
        <HomePage />
      </AppProvider>,
    );

    expect(await screen.findByText("Alpha Profile")).toBeInTheDocument();
    expect(screen.getByText("Beta Firefox")).toBeInTheDocument();
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("reveal_window", undefined));

    // Profiles actions
    fireEvent.click(screen.getByRole("button", { name: "Start" }));
    fireEvent.click(screen.getByRole("button", { name: "Stop" }));
    fireEvent.change(screen.getByLabelText("Website theme for Alpha Profile"), {
      target: { value: "light" },
    });
    fireEvent.click(screen.getByLabelText("Delete Alpha Profile"));
    expect(
      screen.getByRole("alertdialog", { name: "Delete profile confirmation" }),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    fireEvent.click(screen.getByLabelText("Delete Alpha Profile"));
    fireEvent.click(screen.getByRole("button", { name: "Delete profile" }));

    fireEvent.change(screen.getByLabelText("New profile name"), { target: { value: "Gamma" } });
    fireEvent.click(screen.getByRole("button", { name: "Create profile" }));

    // Runtime & device actions
    fireEvent.click(screen.getByRole("button", { name: "Launch Numera Chromium" }));
    fireEvent.click(screen.getByRole("tab", { name: "iPhone (iOS)" }));
    fireEvent.click(screen.getByRole("button", { name: "iPhone 16 Pro" }));
    fireEvent.click(screen.getByRole("switch"));
    fireEvent.click(screen.getByRole("button", { name: /Switch to (light|dark) theme/i }));
    fireEvent.keyDown(window, { key: "=", ctrlKey: true });

    // Updates, Cache (populated + locked), Diagnostics, Donate (wallet copy)
    fireEvent.click(screen.getByRole("button", { name: "Engines & Updates" }));
    fireEvent.click(await screen.findByRole("button", { name: "Check updates" }));
    fireEvent.click(screen.getByRole("button", { name: "Open Releases" }));

    fireEvent.click(screen.getByRole("button", { name: "Storage & Cache" }));
    expect(await screen.findByText(/2 active files protected/i)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    fireEvent.click(screen.getByRole("button", { name: "Preview cleanup" }));
    fireEvent.click(screen.getByRole("button", { name: "Clean cache" }));
    fireEvent.click(screen.getByRole("button", { name: "Delete cached files" }));

    fireEvent.click(screen.getByRole("button", { name: "Diagnostics" }));
    fireEvent.click(await screen.findByRole("button", { name: "Refresh" }));

    fireEvent.click(screen.getByRole("button", { name: "Support & Donate" }));
    expect(await screen.findByText(/bc1qexampleaddress/i)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Copy" }));
    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith("bc1qexampleaddress000000000000000000"),
    );
    expect(await screen.findByText("Copied")).toBeInTheDocument();

    // Titlebar controls inside Tauri runtime
    fireEvent.click(screen.getByRole("button", { name: "Minimize window" }));
    fireEvent.click(screen.getByRole("button", { name: "Maximize or restore window" }));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("window_toggle_maximize", undefined),
    );
  });

  it("shows error toasts when Tauri commands or clipboard reject", async () => {
    (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = {};
    const writeText = vi.fn().mockRejectedValue(new Error("denied"));
    Object.assign(navigator, { clipboard: { writeText } });

    const snap = buildRichSnapshot();
    invokeMock.mockImplementation(async (cmd: string, args?: InvokeArgs) => {
      if (cmd === "get_app_state") {
        return snap;
      }
      if (cmd === "reveal_window") {
        return undefined;
      }
      if (cmd === "switch_view" && typeof args?.view === "string") {
        return { ...snap, view: args.view };
      }
      if (cmd === "launch_engine" || cmd === "open_external_url") {
        throw new Error("daemon offline");
      }
      return snap;
    });

    render(
      <AppProvider>
        <HomePage />
      </AppProvider>,
    );
    await screen.findByText("Alpha Profile");
    fireEvent.click(screen.getByRole("button", { name: "Launch Numera Chromium" }));
    expect(await screen.findByText("daemon offline")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Support & Donate" }));
    fireEvent.click(await screen.findByRole("button", { name: "Repository" }));
    expect(await screen.findByText("Link could not be opened.")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Copy" }));
    expect(await screen.findByText("Clipboard access unavailable.")).toBeInTheDocument();
  });

  it("shows error toast when initial get_app_state fails", async () => {
    (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = {};
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_app_state") {
        throw new Error("boot failure");
      }
      return undefined;
    });
    render(
      <AppProvider>
        <HomePage />
      </AppProvider>,
    );
    expect(await screen.findByText("boot failure")).toBeInTheDocument();
  });

  it("keeps sidebar nav labels accessible when collapsed and closes command palette via button", () => {
    render(
      <AppProvider>
        <HomePage />
      </AppProvider>,
    );
    fireEvent.click(screen.getByRole("button", { name: "Toggle sidebar" }));
    expect(screen.getByRole("button", { name: "Engines & Updates" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Storage & Cache" })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Open command palette" }));
    const closeBtn = screen.getByRole("button", { name: "Close command palette" });
    expect(closeBtn).toBeInTheDocument();
    fireEvent.click(closeBtn);
    expect(screen.queryByRole("dialog", { name: "Command palette" })).not.toBeInTheDocument();
  });

  it("refreshes daemon connection state via retry timer when initial snapshot is standalone", async () => {
    vi.useFakeTimers();
    (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = {};
    let calls = 0;
    listenMock.mockResolvedValue(() => {});
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_app_state") {
        calls += 1;
        return buildRichSnapshot({ daemon_connected: calls >= 2 });
      }
      return undefined;
    });

    render(
      <AppProvider>
        <HomePage />
      </AppProvider>,
    );

    await act(async () => {
      await vi.advanceTimersByTimeAsync(50);
    });
    expect(screen.getByText("Standalone")).toBeInTheDocument();
    expect(calls).toBe(1);

    await act(async () => {
      await vi.advanceTimersByTimeAsync(950);
    });
    expect(screen.getByText("Connected")).toBeInTheDocument();
    expect(calls).toBe(2);
  });

  it("applies pushed numera-state event immediately", async () => {
    vi.useFakeTimers();
    (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = {};
    let pushedHandler: ((ev: { payload: AppSnapshot }) => void) | undefined;
    listenMock.mockImplementation(
      async (eventName: string, handler: (ev: { payload: AppSnapshot }) => void) => {
        if (eventName === "numera-state") {
          pushedHandler = handler;
        }
        return () => {};
      },
    );
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_app_state") {
        return buildRichSnapshot({ daemon_connected: false });
      }
      return undefined;
    });

    render(
      <AppProvider>
        <HomePage />
      </AppProvider>,
    );

    await act(async () => {
      await vi.advanceTimersByTimeAsync(50);
    });
    expect(screen.getByText("Standalone")).toBeInTheDocument();
    expect(pushedHandler).toBeDefined();

    await act(async () => {
      pushedHandler?.({ payload: buildRichSnapshot({ daemon_connected: true }) });
      await vi.advanceTimersByTimeAsync(10);
    });
    expect(screen.getByText("Connected")).toBeInTheDocument();
  });
});
