import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import HomePage from "@/app/page";
import { FALLBACK_SNAPSHOT } from "@/lib/fallback";
import { AppProvider, useApp } from "@/lib/store";
import type { AppSnapshot } from "@/lib/types";

const invokeMock = vi.fn();
const listenMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: Array<unknown>) => invokeMock(...args),
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: (...args: Array<unknown>) => listenMock(...args),
}));

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

const initial: AppSnapshot = { ...FALLBACK_SNAPSHOT, daemon_connected: false };
const stale: AppSnapshot = { ...initial, daemon_connected: true, status_message: "Old retry" };
const cache: AppSnapshot = {
  ...initial,
  view: "cache",
  cache: { ...initial.cache, total_bytes: 4096, file_count: 3 },
  status_message: "New cache response",
};

function StateProbe() {
  const { state } = useApp();
  return (
    <output data-testid="snapshot-status" data-connected={state.daemon_connected}>
      {state.status_message}
    </output>
  );
}

async function start() {
  (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = {};
  const retry = deferred<AppSnapshot>();
  const action = deferred<AppSnapshot>();
  const listener = vi.fn();
  let emit: ((event: { payload: AppSnapshot }) => void) | undefined;
  let reads = 0;
  listenMock.mockImplementation(
    async (_event: string, handle: (event: { payload: AppSnapshot }) => void) => {
      emit = handle;
      return listener;
    },
  );
  invokeMock.mockImplementation(async (command: string) => {
    if (command === "get_app_state") {
      reads += 1;
      return reads === 1 ? initial : retry.promise;
    }
    if (command === "switch_view") {
      return action.promise;
    }
    return undefined;
  });
  render(
    <AppProvider>
      <HomePage />
      <StateProbe />
    </AppProvider>,
  );
  await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("reveal_window", undefined));
  await waitFor(() => expect(emit).toBeDefined());
  expect(screen.getByText("Standalone")).toBeInTheDocument();

  return {
    retry,
    action,
    reads: () => reads,
    emit: (snapshot: AppSnapshot) => emit!({ payload: snapshot }),
  };
}

async function waitForRetry(reads: () => number) {
  await waitFor(() => expect(reads()).toBe(2), { timeout: 2500 });
}

async function navigateToCache() {
  fireEvent.click(screen.getByRole("button", { name: "Storage & Cache" }));
  await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("switch_view", { view: "cache" }));
  expect(await screen.findByRole("heading", { name: "Storage & Cache" })).toBeInTheDocument();
}

function expectNewCache() {
  expect(screen.getByRole("heading", { name: "Storage & Cache" })).toBeInTheDocument();
  expect(screen.getByText("4.0 KB")).toBeInTheDocument();
  expect(screen.getByTestId("snapshot-status")).toHaveTextContent("New cache response");
}

afterEach(() => {
  cleanup();
  invokeMock.mockReset();
  listenMock.mockReset();
  delete (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
});

describe("background startup retry freshness", () => {
  it("does not overwrite completed user navigation and its updated report", async () => {
    const { retry, action, reads } = await start();
    await waitForRetry(reads);
    await navigateToCache();
    await act(async () => action.resolve(cache));
    expectNewCache();

    await act(async () => retry.resolve(stale));
    expectNewCache();
  });

  it("invalidates the pending retry when the user begins an action, before its response", async () => {
    const { retry, action, reads } = await start();
    await waitForRetry(reads);
    await navigateToCache();
    await act(async () => retry.resolve(stale));
    expect(screen.getByRole("heading", { name: "Storage & Cache" })).toBeInTheDocument();
    expect(screen.getByTestId("snapshot-status")).not.toHaveTextContent("Old retry");

    await act(async () => action.resolve(cache));
    expectNewCache();
  });

  it("preserves a newer authoritative event over the pending retry and accepts subsequent events", async () => {
    const { retry, reads, emit } = await start();
    await waitForRetry(reads);
    await act(async () => emit({ ...cache, daemon_connected: true }));
    expect(await screen.findByRole("heading", { name: "Storage & Cache" })).toBeInTheDocument();
    expectNewCache();

    await act(async () => retry.resolve(stale));
    expectNewCache();
    expect(screen.getByTestId("snapshot-status")).toHaveAttribute("data-connected", "true");
    await act(async () =>
      emit({ ...cache, daemon_connected: true, cache: { ...cache.cache, total_bytes: 8192 } }),
    );
    expect(screen.getByText("8.0 KB")).toBeInTheDocument();
  });

  it("retains normal standalone-to-connected refresh when there is no newer activity", async () => {
    const { retry, reads, emit } = await start();
    await waitForRetry(reads);
    await act(async () => retry.resolve(stale));
    expect(screen.getByText("Connected")).toBeInTheDocument();
    expect(screen.getByTestId("snapshot-status")).toHaveTextContent("Old retry");
    expect(reads()).toBe(2);

    await act(async () => emit({ ...cache, daemon_connected: true }));
    expect(await screen.findByRole("heading", { name: "Storage & Cache" })).toBeInTheDocument();
    expectNewCache();
  });

  it("does not issue the scheduled retry when a newer snapshot arrives before dispatch", async () => {
    const { reads, emit } = await start();
    await act(async () => emit({ ...cache, daemon_connected: true }));
    expect(await screen.findByRole("heading", { name: "Storage & Cache" })).toBeInTheDocument();
    await act(async () => {
      await new Promise((resolve) => {
        window.setTimeout(resolve, 1000);
      });
    });
    expect(reads()).toBe(1);
    expectNewCache();
  });
});
