import { create } from "zustand";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { AppConfig, RenameSubmitMode, SelectionProbeResult } from "../types/config";
import { DEFAULT_ENABLED_SLICES } from "../data/slices";

export const DEFAULT_CONFIG: AppConfig = {
  launchOnStartup: false,
  theme: "system",
  toastDurationMs: 6000,
  globalShortcut: "Ctrl+Alt+Space",
  enabledSlices: { ...DEFAULT_ENABLED_SLICES },
};

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

type SaveStatus = "idle" | "saving" | "saved" | "error";

export interface DispatchWheelActionArgs {
  sliceId: string;
  sliceLabel: string;
  subOptionId?: string | null;
  subOptionLabel?: string | null;
  files: string[];
}

interface AppStoreState {
  config: AppConfig;
  hooksPaused: boolean;
  isLoading: boolean;
  saveStatus: SaveStatus;
  errorMessage: string | null;
  load: () => Promise<() => void>;
  updateConfig: (partial: Partial<AppConfig>) => Promise<void>;
  toggleSlice: (sliceId: string) => Promise<void>;
  setModeSlicesEnabled: (sliceIds: string[], enabled: boolean) => Promise<void>;
  setHooksPaused: (paused: boolean) => Promise<void>;
  spawnOverlayPreview: () => Promise<void>;
  hideOverlay: () => Promise<void>;
  setSubmenuExpanded: (expanded: boolean) => Promise<void>;
  dispatchWheelAction: (args: DispatchWheelActionArgs) => Promise<void>;
  undoAction: (undoId: number | null | undefined, paths: string[]) => Promise<string>;
  undoCreatedPaths: (paths: string[]) => Promise<void>;
  showInFolder: (path: string) => Promise<void>;
  hideToast: () => Promise<void>;
  getPendingRenamePaths: () => Promise<string[]>;
  submitRename: (args: {
    files: string[];
    mode: RenameSubmitMode;
    customName?: string | null;
  }) => Promise<void>;
  hideRenamePrompt: () => Promise<void>;
  probeSelection: () => Promise<SelectionProbeResult | null>;
}

let saveBadgeTimer: ReturnType<typeof setTimeout> | null = null;

export const useAppStore = create<AppStoreState>((set, get) => ({
  config: DEFAULT_CONFIG,
  hooksPaused: false,
  isLoading: true,
  saveStatus: "idle",
  errorMessage: null,

  load: async () => {
    const unlisteners: UnlistenFn[] = [];

    if (!isTauriRuntime()) {
      set({ isLoading: false });
      return () => {};
    }

    try {
      const [loadedConfig, paused] = await Promise.all([
        invoke<AppConfig>("get_config"),
        invoke<boolean>("get_hooks_paused"),
      ]);
      set({
        config: {
          ...DEFAULT_CONFIG,
          ...loadedConfig,
          enabledSlices: {
            ...DEFAULT_ENABLED_SLICES,
            ...(loadedConfig.enabledSlices ?? {}),
          },
        },
        hooksPaused: paused,
        isLoading: false,
        errorMessage: null,
      });

      const unlistenConfig = await listen<AppConfig>("config-updated", (event) => {
        set({
          config: {
            ...DEFAULT_CONFIG,
            ...event.payload,
            enabledSlices: {
              ...DEFAULT_ENABLED_SLICES,
              ...(event.payload.enabledSlices ?? {}),
            },
          },
        });
      });

      const unlistenPause = await listen<boolean>("hooks-pause-changed", (event) => {
        set({ hooksPaused: event.payload });
      });

      unlisteners.push(unlistenConfig, unlistenPause);
    } catch (err) {
      set({
        isLoading: false,
        errorMessage: err instanceof Error ? err.message : String(err),
      });
    }

    return () => {
      for (const unlisten of unlisteners) {
        unlisten();
      }
    };
  },

  updateConfig: async (partial) => {
    const previous = get().config;
    const next: AppConfig = {
      ...previous,
      ...partial,
      enabledSlices: partial.enabledSlices
        ? { ...partial.enabledSlices }
        : { ...previous.enabledSlices },
    };

    set({ config: next, saveStatus: "saving", errorMessage: null });

    if (!isTauriRuntime()) {
      set({ saveStatus: "saved" });
      return;
    }

    try {
      const saved = await invoke<AppConfig>("save_config", { newConfig: next });
      set({ config: saved, saveStatus: "saved" });
      if (saveBadgeTimer) clearTimeout(saveBadgeTimer);
      saveBadgeTimer = setTimeout(() => {
        set({ saveStatus: "idle" });
      }, 1800);
    } catch (err) {
      set({
        config: previous,
        saveStatus: "error",
        errorMessage: err instanceof Error ? err.message : String(err),
      });
    }
  },

  toggleSlice: async (sliceId) => {
    const current = get().config.enabledSlices;
    const nextEnabled = current[sliceId] === false;
    await get().updateConfig({
      enabledSlices: {
        ...current,
        [sliceId]: nextEnabled,
      },
    });
  },

  setModeSlicesEnabled: async (sliceIds, enabled) => {
    const nextSlices = { ...get().config.enabledSlices };
    for (const id of sliceIds) {
      nextSlices[id] = enabled;
    }
    await get().updateConfig({ enabledSlices: nextSlices });
  },

  setHooksPaused: async (paused) => {
    set({ hooksPaused: paused });
    if (!isTauriRuntime()) return;
    try {
      const confirmed = await invoke<boolean>("set_hooks_paused", { paused });
      set({ hooksPaused: confirmed });
    } catch (err) {
      set({
        errorMessage: err instanceof Error ? err.message : String(err),
      });
    }
  },

  spawnOverlayPreview: async () => {
    if (!isTauriRuntime()) return;
    try {
      await invoke("show_overlay_preview");
    } catch (err) {
      set({
        errorMessage: err instanceof Error ? err.message : String(err),
      });
    }
  },

  hideOverlay: async () => {
    if (!isTauriRuntime()) return;
    try {
      await invoke("hide_overlay");
    } catch (err) {
      set({
        errorMessage: err instanceof Error ? err.message : String(err),
      });
    }
  },

  setSubmenuExpanded: async (expanded) => {
    if (!isTauriRuntime()) return;
    try {
      await invoke("set_overlay_submenu_expanded", { expanded });
    } catch {
      // Ignore if called outside Tauri
    }
  },

  dispatchWheelAction: async ({
    sliceId,
    sliceLabel,
    subOptionId = null,
    subOptionLabel = null,
    files,
  }) => {
    if (!isTauriRuntime()) return;
    try {
      await invoke("dispatch_wheel_action", {
        sliceId,
        sliceLabel,
        subOptionId,
        subOptionLabel,
        files,
      });
    } catch (err) {
      set({
        errorMessage: err instanceof Error ? err.message : String(err),
      });
    }
  },

  hideToast: async () => {
    if (!isTauriRuntime()) return;
    try {
      await invoke("hide_toast");
    } catch {
      // Ignore dismiss error if already hidden
    }
  },

  getPendingRenamePaths: async () => {
    if (!isTauriRuntime()) return [];
    try {
      return await invoke<string[]>("get_pending_rename_paths");
    } catch {
      return [];
    }
  },

  submitRename: async ({ files, mode, customName = null }) => {
    if (!isTauriRuntime()) return;
    try {
      await invoke("submit_rename", {
        files,
        mode,
        customName,
      });
    } catch (err) {
      set({
        errorMessage: err instanceof Error ? err.message : String(err),
      });
    }
  },

  hideRenamePrompt: async () => {
    if (!isTauriRuntime()) return;
    try {
      await invoke("hide_rename_prompt");
    } catch {
      // Ignore dismiss error if already hidden
    }
  },

  undoAction: async (undoId, paths) => {
    if (!isTauriRuntime()) return "Undone";
    return await invoke<string>("undo_action", { undoId: undoId ?? null, paths });
  },

  undoCreatedPaths: async (paths) => {
    if (!isTauriRuntime() || paths.length === 0) return;
    await invoke("undo_created_paths", { paths });
  },

  showInFolder: async (path) => {
    if (!isTauriRuntime() || !path) return;
    await invoke("show_in_folder", { path });
  },

  probeSelection: async () => {
    if (!isTauriRuntime()) return null;
    try {
      return await invoke<SelectionProbeResult>("probe_active_selection");
    } catch (err) {
      set({
        errorMessage: err instanceof Error ? err.message : String(err),
      });
      return null;
    }
  },
}));
