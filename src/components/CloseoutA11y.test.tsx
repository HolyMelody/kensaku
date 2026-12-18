// @vitest-environment jsdom
import { act, type ReactNode } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/app", () => ({ getVersion: vi.fn().mockResolvedValue("1.0.20") }));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    setSkipTaskbar: vi.fn().mockResolvedValue(undefined),
    setAlwaysOnTop: vi.fn().mockResolvedValue(undefined),
    setDecorations: vi.fn().mockResolvedValue(undefined),
    minimize: vi.fn().mockResolvedValue(undefined),
  }),
}));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("react-i18next", () => ({
  // i18n/config.ts registers this plugin at import time; a stub keeps init a no-op.
  initReactI18next: { type: "3rdParty", init: () => {} },
  useTranslation: () => ({
    t: (key: string) => key,
    i18n: { language: "en", changeLanguage: vi.fn() },
    ready: true,
  }),
}));

import { PreviewDialog } from "./PreviewDialog";
import { DetailsDialog } from "./DetailsDialog";
import { SetupModal } from "./SetupModal";
import { Settings } from "./SettingsModal";
import { emptyStats, type SearchResult } from "../types";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const result: SearchResult = {
  path: "/synthetic/note.txt",
  filename: "note.txt",
  snippet: "hello",
  score: 1.25,
  file_size: 100,
  modified: 0,
  is_dir: false,
  match_type: "Content",
};

const baseConfig: Record<string, unknown> = {
  watched_dirs: ["/synthetic"],
  excluded_dirs: [],
  excluded_extensions: [],
  shortcut: "Alt+Space",
  max_results: 50,
  is_setup_complete: false,
  app_mode: "launcher",
  close_to_background: true,
  theme: "dark",
  language: null,
  content_max_file_size_mb: 50,
  ocr_enabled: false,
  semantic_enabled: false,
  auto_update: false,
  auto_install_updates: false,
};

/** Minimal answers for every command the settings/setup panels call on mount. */
function answer(command: string): unknown {
  switch (command) {
    case "get_config":
      return baseConfig;
    case "get_autostart":
    case "is_setup_configured":
    case "get_reset_pending":
      return false;
    case "get_stats": {
      const stats = emptyStats();
      stats.runtime.decode_budget_bytes = 512 * 1024 * 1024;
      return stats;
    }
    case "get_indexing_status":
      return { is_indexing: false, files: 0, content_docs: 0 };
    case "get_ocr_status":
      return { enabled: false, engine: "accurate", languages: [] };
    case "get_suggested_directories":
    case "agent_connect_status":
      return [];
    case "read_file_content":
      return "hello";
    default:
      return undefined;
  }
}

let host: HTMLDivElement;
let root: Root;

beforeEach(() => {
  vi.mocked(invoke).mockReset().mockImplementation(async (cmd: unknown) => answer(String(cmd)));
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

async function render(node: ReactNode) {
  await act(async () => {
    root.render(node);
  });
}

describe("dialog semantics after LC-20", () => {
  it("PreviewDialog is a labelled modal dialog", async () => {
    await render(<PreviewDialog result={result} onOpen={() => {}} onClose={() => {}} />);
    const dialog = host.querySelector('[role="dialog"]');
    expect(dialog?.getAttribute("aria-modal")).toBe("true");
    expect(dialog?.getAttribute("aria-label")).toBe("preview.title");
  });

  it("DetailsDialog is a labelled modal dialog", async () => {
    await render(<DetailsDialog result={result} onClose={() => {}} />);
    const dialog = host.querySelector('[role="dialog"]');
    expect(dialog?.getAttribute("aria-modal")).toBe("true");
    expect(dialog?.getAttribute("aria-label")).toBe("title");
  });

  it("SetupModal names its dialog after the current step", async () => {
    await render(<SetupModal onSetupCompleted={() => {}} />);
    const dialog = host.querySelector('[role="dialog"]');
    expect(dialog?.getAttribute("aria-modal")).toBe("true");
    expect(dialog?.getAttribute("aria-label")).toBe("folders.title");
  });
});

describe("dialog focus containment after LC-25", () => {
  /* These cases mount on their own root: they assert what happens *during*
     unmount (focus restoration), so they must control that moment instead of
     leaving it to the shared afterEach. */
  let localHost: HTMLDivElement;
  let localRoot: Root;

  beforeEach(() => {
    localHost = document.createElement("div");
    document.body.appendChild(localHost);
    localRoot = createRoot(localHost);
  });

  afterEach(async () => {
    await act(async () => localRoot.unmount());
    localHost.remove();
    document.querySelectorAll("body > button").forEach((node) => node.remove());
  });

  /** A trigger outside the dialog, so focus restoration has somewhere to go. */
  function withTrigger(): HTMLButtonElement {
    const trigger = document.createElement("button");
    trigger.textContent = "row";
    document.body.appendChild(trigger);
    trigger.focus();
    return trigger;
  }

  function key(name: string, shiftKey = false) {
    // `cancelable` matters: preventDefault() on a non-cancelable event leaves
    // defaultPrevented false, and the assertion would then read as "not trapped"
    // even though the handler ran.
    const event = new KeyboardEvent("keydown", { key: name, shiftKey, bubbles: true, cancelable: true });
    act(() => {
      document.dispatchEvent(event);
    });
    return event;
  }

  it("moves focus into the preview dialog, traps Tab, and restores it on close", async () => {
    const trigger = withTrigger();
    await act(async () => {
      localRoot.render(<PreviewDialog result={result} onOpen={() => {}} onClose={() => {}} />);
    });
    const dialog = localHost.querySelector<HTMLElement>('[role="dialog"]')!;

    expect(dialog.getAttribute("tabindex")).toBe("-1");
    expect(dialog.getAttribute("aria-describedby")).toBeTruthy();
    expect(dialog.contains(document.activeElement), "focus starts inside").toBe(true);

    // Tab from the last control wraps to the first instead of escaping.
    const controls = Array.from(dialog.querySelectorAll<HTMLElement>("button"));
    controls[controls.length - 1].focus();
    const tab = key("Tab");
    expect(tab.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(controls[0]);

    // Shift+Tab from the first control wraps to the last.
    controls[0].focus();
    const back = key("Tab", true);
    expect(back.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(controls[controls.length - 1]);

    // Focus moved out (a click on the scrim, a script) is pulled back inside.
    trigger.focus();
    act(() => {
      trigger.dispatchEvent(new FocusEvent("focusin", { bubbles: true }));
    });
    expect(dialog.contains(document.activeElement), "focus pulled back inside").toBe(true);

    await act(async () => localRoot.unmount());
    expect(document.activeElement, "focus restored to the trigger").toBe(trigger);
  });

  it("restores focus for the details dialog", async () => {
    const trigger = withTrigger();
    await act(async () => {
      localRoot.render(<DetailsDialog result={result} onClose={() => {}} />);
    });
    const dialog = localHost.querySelector<HTMLElement>('[role="dialog"]')!;
    expect(dialog.contains(document.activeElement), "focus starts inside").toBe(true);
    await act(async () => localRoot.unmount());
    expect(document.activeElement, "focus restored to the trigger").toBe(trigger);
  });
});

describe("settings: Performance & memory card", () => {
  it("renders the thread stepper and the live decode budget, and saves the thread count", async () => {
    await render(<Settings onClose={() => {}} initialSection="general" onConfigSaved={() => {}} />);

    const title = Array.from(host.querySelectorAll("p")).find(
      (p) => p.textContent === "performance.title",
    );
    expect(title, "performance card title is rendered").toBeTruthy();
    const card = title?.closest("section");
    expect(card, "performance card section is rendered").toBeTruthy();

    // The thread row: Field row = label paragraph -> text column -> row div.
    const threadLabel = Array.from(card!.querySelectorAll("p")).find(
      (p) => p.textContent === "performance.nameSearchThreads",
    );
    expect(threadLabel).toBeTruthy();
    const threadRow = threadLabel!.parentElement!.parentElement!;
    expect(threadRow.textContent).toContain("performance.nameSearchThreadsDescription");

    // Decode budget comes from get_stats().runtime.decode_budget_bytes (512 MiB).
    const budgetLabel = Array.from(card!.querySelectorAll("p")).find(
      (p) => p.textContent === "performance.decodeBudget",
    );
    expect(budgetLabel).toBeTruthy();
    const budgetRow = budgetLabel!.parentElement!.parentElement!;
    expect(budgetRow.textContent).toContain("performance.decodeBudgetDescription");
    expect(budgetRow.textContent, "decode budget shows the runtime value").toContain("512 MB");
    expect(budgetRow.textContent).not.toContain("performance.decodeBudgetUnknown");

    // Default thread count mirrors the backend default ((cores/2).clamp(4,8)); jsdom has no
    // hardwareConcurrency, so the helper falls back to 8 cores -> 4.
    const increase = threadRow.querySelector('button[aria-label="stepper.increase"]');
    const decrease = threadRow.querySelector('button[aria-label="stepper.decrease"]');
    expect(increase, "thread stepper is present").toBeTruthy();
    expect(decrease, "stepper carries the decrease label").toBeTruthy();
    expect(increase?.previousElementSibling?.textContent).toBe("4");

    // Saving without edits is disabled; stepping up marks the config dirty.
    const saveButton = Array.from(host.querySelectorAll("footer button")).find(
      (b) => b.textContent?.trim() === "footer.save",
    );
    expect(saveButton?.hasAttribute("disabled")).toBe(true);

    await act(async () => {
      (increase as HTMLButtonElement).click();
    });
    expect(increase?.previousElementSibling?.textContent).toBe("5");
    expect(saveButton?.hasAttribute("disabled")).toBe(false);

    await act(async () => {
      (saveButton as HTMLButtonElement).click();
    });
    const saveCall = vi
      .mocked(invoke)
      .mock.calls.find(([cmd]) => cmd === "save_config") as [string, { config: Record<string, unknown> }] | undefined;
    expect(saveCall).toBeTruthy();
    expect(saveCall?.[1].config.name_search_threads).toBe(5);
  });
});