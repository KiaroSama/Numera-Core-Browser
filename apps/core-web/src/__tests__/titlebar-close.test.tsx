import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { Titlebar } from "@/components/shell/Titlebar";
import { TooltipProvider } from "@/components/shell/Tooltip";
import { desktopApi, isTauriRuntime } from "@/lib/tauri";

const { pushToast } = vi.hoisted(() => ({ pushToast: vi.fn() }));

vi.mock("@/lib/store", () => ({
  useApp: () => ({
    state: { view: "runtime", font_scale: 1 },
    resolvedTheme: "dark",
    pushToast,
  }),
}));

vi.mock("@/lib/tauri", () => ({
  desktopApi: { windowClose: vi.fn() },
  isTauriRuntime: vi.fn(),
}));

describe("Titlebar window close", () => {
  let oldStyle: string | null;

  beforeEach(() => {
    oldStyle = document.body.getAttribute("style");
    document.body.style.setProperty("opacity", "0.8", "important");
    document.body.style.setProperty("transition", "color 10ms", "important");
    vi.useFakeTimers();
  });

  afterEach(() => {
    if (oldStyle === null) {
      document.body.removeAttribute("style");
    } else {
      document.body.setAttribute("style", oldStyle);
    }
    vi.resetAllMocks();
    vi.useRealTimers();
  });

  function closeButton() {
    render(
      <TooltipProvider>
        <Titlebar />
      </TooltipProvider>,
    );
    return screen.getByRole("button", { name: "Close window" });
  }

  it("restores styles after failed close, coalesces clicks and permits retry", async () => {
    vi.mocked(isTauriRuntime).mockReturnValue(true);
    let reject!: (reason: Error) => void;
    vi.mocked(desktopApi.windowClose)
      .mockImplementationOnce(
        () =>
          new Promise<void>((_, fail) => {
            reject = fail;
          }),
      )
      .mockResolvedValueOnce(undefined);

    const button = closeButton();
    fireEvent.click(button);
    fireEvent.click(button);
    expect(document.body.style.opacity).toBe("0");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(179);
    });
    expect(desktopApi.windowClose).not.toHaveBeenCalled();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1);
    });
    expect(desktopApi.windowClose).toHaveBeenCalledTimes(1);

    fireEvent.click(button);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(180);
    });
    expect(desktopApi.windowClose).toHaveBeenCalledTimes(1);
    await act(async () => {
      reject(new Error("synthetic close failure"));
    });

    expect(document.body.style.opacity).toBe("0.8");
    expect(document.body.style.transition).toBe("color 10ms");
    expect(document.body.style.getPropertyPriority("opacity")).toBe("important");
    expect(document.body.style.getPropertyPriority("transition")).toBe("important");
    expect(pushToast).toHaveBeenCalledExactlyOnceWith("Window could not be closed.", "error");

    fireEvent.click(button);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(180);
    });
    expect(desktopApi.windowClose).toHaveBeenCalledTimes(2);
    expect(pushToast).toHaveBeenCalledTimes(1);
  });

  it("does not fade or invoke native close in web preview", async () => {
    vi.mocked(isTauriRuntime).mockReturnValue(false);
    fireEvent.click(closeButton());
    await act(async () => {
      await vi.advanceTimersByTimeAsync(180);
    });
    expect(document.body.style.opacity).toBe("0.8");
    expect(document.body.style.transition).toBe("color 10ms");
    expect(desktopApi.windowClose).not.toHaveBeenCalled();
    expect(pushToast).not.toHaveBeenCalled();
  });
});
