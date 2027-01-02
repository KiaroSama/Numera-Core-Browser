import { afterEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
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
  desktopApi: { windowToggleMaximize: vi.fn() },
  isTauriRuntime: vi.fn(),
}));

afterEach(() => {
  vi.resetAllMocks();
});

function maximizeButton() {
  render(
    <TooltipProvider>
      <Titlebar />
    </TooltipProvider>,
  );
  return screen.getByRole("button", { name: "Maximize or restore window" });
}

describe("Titlebar maximize or restore", () => {
  it.each(["Window state could not be read.", "Window could not be maximized or restored."])(
    "reports %s and permits retry",
    async (message) => {
      vi.mocked(isTauriRuntime).mockReturnValue(true);
      vi.mocked(desktopApi.windowToggleMaximize)
        .mockRejectedValueOnce(message)
        .mockResolvedValueOnce(true);
      const button = maximizeButton();

      fireEvent.click(button);
      await waitFor(() => {
        expect(pushToast).toHaveBeenCalledExactlyOnceWith(
          "Window could not be maximized or restored.",
          "error",
        );
      });

      await act(async () => {
        fireEvent.click(button);
      });
      expect(desktopApi.windowToggleMaximize).toHaveBeenCalledTimes(2);
      expect(pushToast).toHaveBeenCalledTimes(1);
    },
  );

  it("does not invoke a native window action in web preview", () => {
    vi.mocked(isTauriRuntime).mockReturnValue(false);
    fireEvent.click(maximizeButton());
    expect(desktopApi.windowToggleMaximize).not.toHaveBeenCalled();
    expect(pushToast).not.toHaveBeenCalled();
  });
});
