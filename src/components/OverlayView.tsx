import { useCallback, useEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import { listen } from "@tauri-apps/api/event";
import { hitTestWheel, RadialWheel } from "./RadialWheel";
import { getFilteredWheelContext } from "../data/slices";
import { isTauriRuntime, useAppStore } from "../stores/useAppStore";
import type {
  OverlayCursorMovePayload,
  OverlayCycleModePayload,
  OverlayDragReleasePayload,
  OverlayOleDropPayload,
  OverlayOleEnterPayload,
  OverlayOpenedPayload,
  SliceDefinition,
  SubOption,
  WheelMode,
} from "../types/config";

export function OverlayView({ resolvedTheme }: { resolvedTheme: "dark" | "light" }) {
  const { config, hooksPaused, hideOverlay, setSubmenuExpanded, dispatchWheelAction } =
    useAppStore();
  const [mode, setMode] = useState<WheelMode>("convert");
  const [trigger, setTrigger] = useState<string>("drag");
  const [activeFiles, setActiveFiles] = useState<string[]>([]);
  const [dragPointer, setDragPointer] = useState<{ x: number; y: number } | null>(null);

  const filteredCtx = useMemo(
    () => getFilteredWheelContext(activeFiles, config.enabledSlices),
    [activeFiles, config.enabledSlices]
  );

  const expandedSliceIndexRef = useRef<number | null>(null);
  const modeRef = useRef<WheelMode>(mode);
  const activeFilesRef = useRef<string[]>(activeFiles);
  const dragFilesRef = useRef<string[]>([]);
  const enabledSlicesRef = useRef(config.enabledSlices);
  const filteredCtxRef = useRef(filteredCtx);
  const currentSessionIdRef = useRef<number>(0);
  const handledSessionIdRef = useRef<number | null>(null);
  const userCycledModeRef = useRef<boolean>(false);
  const hooksPausedRef = useRef<boolean>(hooksPaused);
  const lastCycleSeqRef = useRef<number>(0);

  modeRef.current = mode;
  activeFilesRef.current = activeFiles;
  enabledSlicesRef.current = config.enabledSlices;
  filteredCtxRef.current = filteredCtx;
  hooksPausedRef.current = hooksPaused;

  useEffect(() => {
    if (!filteredCtx.availableModes.includes(mode)) {
      setMode(filteredCtx.initialMode);
    }
  }, [filteredCtx, mode]);

  useEffect(() => {
    document.documentElement.classList.add("overlay-mode");
    return () => {
      document.documentElement.classList.remove("overlay-mode");
    };
  }, []);

  const cycleMode = useCallback(() => {
    userCycledModeRef.current = true;
    expandedSliceIndexRef.current = null;
    void setSubmenuExpanded(false);
    setMode((prev) => {
      const modes = filteredCtxRef.current.availableModes;
      if (modes.length <= 1) return prev;
      const idx = modes.indexOf(prev);
      const next = idx === -1 ? modes[0] : modes[(idx + 1) % modes.length];
      modeRef.current = next;
      return next;
    });
  }, [setSubmenuExpanded]);

  const commitDropAt = useCallback(
    (x: number, y: number, droppedPaths?: string[], sessionId?: number) => {
      const sid = sessionId ?? currentSessionIdRef.current;
      if (handledSessionIdRef.current === sid) {
        return;
      }
      handledSessionIdRef.current = sid;

      const files =
        droppedPaths && droppedPaths.length > 0
          ? droppedPaths
          : dragFilesRef.current.length > 0
          ? dragFilesRef.current
          : activeFilesRef.current;

      const ctx = getFilteredWheelContext(files, enabledSlicesRef.current);
      const currentMode = ctx.availableModes.includes(modeRef.current)
        ? modeRef.current
        : ctx.initialMode;
      const currentSlices = ctx.slicesByMode[currentMode];

      const hit = hitTestWheel(
        x,
        y,
        currentSlices,
        expandedSliceIndexRef.current
      );

      setDragPointer(null);

      if ((hit.kind === "slice" || hit.kind === "suboption") && hit.slice && files.length > 0) {
        void dispatchWheelAction({
          sliceId: hit.slice.id,
          sliceLabel: hit.slice.label,
          subOptionId: hit.subOption?.id ?? null,
          subOptionLabel: hit.subOption?.label ?? null,
          files,
        });
      } else {
        void hideOverlay();
      }
    },
    [dispatchWheelAction, hideOverlay]
  );

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (isTauriRuntime() && !hooksPausedRef.current) {
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        void hideOverlay();
      } else if (e.key === "Shift" && !e.repeat) {
        e.preventDefault();
        cycleMode();
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [cycleMode, hideOverlay]);

  useEffect(() => {
    if (!isTauriRuntime()) return;

    let cancelled = false;
    const cleanups: (() => void)[] = [];
    const register = (p: Promise<() => void>) => {
      void p.then((fn) => {
        if (cancelled) {
          fn();
        } else {
          cleanups.push(fn);
        }
      });
    };

    register(
      listen<OverlayOpenedPayload>("overlay-opened", (event) => {
        const payload = event.payload;
        currentSessionIdRef.current = payload?.sessionId ?? Date.now();
        handledSessionIdRef.current = null;
        userCycledModeRef.current = false;
        expandedSliceIndexRef.current = null;
        void setSubmenuExpanded(false);
        setTrigger(payload?.trigger ?? "shortcut");
        const files =
          payload?.files && payload.files.length > 0
            ? payload.files
            : payload?.clipboardImage?.path
            ? [payload.clipboardImage.path]
            : [];
        setActiveFiles(files);
        dragFilesRef.current = [];
        setDragPointer(null);

        const nextCtx = getFilteredWheelContext(files, enabledSlicesRef.current);
        setMode(nextCtx.initialMode);
      })
    );

    register(
      listen<OverlayOleEnterPayload>("overlay-ole-enter", (event) => {
        const payload = event.payload;
        if (payload.paths && payload.paths.length > 0) {
          const samePaths =
            payload.paths.length === activeFilesRef.current.length &&
            payload.paths.every((p, idx) => p === activeFilesRef.current[idx]);
          dragFilesRef.current = payload.paths;
          if (!samePaths) {
            setActiveFiles(payload.paths);
          }
          const nextCtx = getFilteredWheelContext(
            payload.paths,
            enabledSlicesRef.current
          );
          if (
            !userCycledModeRef.current ||
            !nextCtx.availableModes.includes(modeRef.current)
          ) {
            setMode(nextCtx.initialMode);
          }
        }
        setDragPointer({ x: payload.x, y: payload.y });
      })
    );

    register(
      listen<OverlayCursorMovePayload>("overlay-cursor-move", (event) => {
        setDragPointer({ x: event.payload.x, y: event.payload.y });
      })
    );

    register(
      listen<OverlayOleDropPayload>("overlay-ole-drop", (event) => {
        commitDropAt(
          event.payload.x,
          event.payload.y,
          event.payload.paths,
          event.payload.sessionId
        );
      })
    );

    register(
      listen<OverlayDragReleasePayload>("overlay-drag-release", (event) => {
        commitDropAt(
          event.payload.x,
          event.payload.y,
          undefined,
          event.payload.sessionId
        );
      })
    );

    register(
      listen<OverlayCycleModePayload>("overlay-cycle-mode", (event) => {
        const seq = event.payload?.seq;
        if (typeof seq === "number") {
          if (seq <= lastCycleSeqRef.current) return;
          lastCycleSeqRef.current = seq;
        }
        cycleMode();
      })
    );

    register(
      listen("overlay-closed", () => {
        userCycledModeRef.current = false;
        setDragPointer(null);
        dragFilesRef.current = [];
        expandedSliceIndexRef.current = null;
        void setSubmenuExpanded(false);
      })
    );

    return () => {
      cancelled = true;
      for (const fn of cleanups) fn();
    };
  }, [commitDropAt, cycleMode, setSubmenuExpanded]);

  const handleSelectSlice = (slice: SliceDefinition, subOption?: SubOption) => {
    void dispatchWheelAction({
      sliceId: slice.id,
      sliceLabel: slice.label,
      subOptionId: subOption?.id ?? null,
      subOptionLabel: subOption?.label ?? null,
      files: activeFilesRef.current,
    });
  };

  const activeMode = filteredCtx.availableModes.includes(mode)
    ? mode
    : filteredCtx.initialMode;

  const handleBackgroundMouseDown = (e: MouseEvent<HTMLDivElement>) => {
    if (e.button === 2) {
      e.preventDefault();
      void hideOverlay();
      return;
    }
    if (trigger !== "drag" && e.button === 0) {
      const currentSlices = filteredCtxRef.current.slicesByMode[activeMode];
      const hit = hitTestWheel(
        e.clientX,
        e.clientY,
        currentSlices,
        expandedSliceIndexRef.current
      );
      if (hit.kind === "outside") {
        void hideOverlay();
      }
    }
  };

  return (
    <div
      className="flex h-full w-full items-center justify-center bg-transparent"
      onMouseDown={handleBackgroundMouseDown}
      onContextMenu={(e) => {
        e.preventDefault();
        void hideOverlay();
      }}
    >
      <div
        className="flex h-[424px] w-[424px] items-center justify-center rounded-full"
        style={{ backgroundColor: "rgba(0, 0, 0, 0.004)" }}
      >
        <RadialWheel
          mode={activeMode}
          enabledSlices={config.enabledSlices}
          slicesOverride={filteredCtx.slicesByMode[activeMode]}
          availableModes={filteredCtx.availableModes}
          isDark={resolvedTheme === "dark"}
          externalPointer={dragPointer}
          cancelOnCenterClick={trigger === "drag"}
          onExpandedSliceChange={(idx) => {
            expandedSliceIndexRef.current = idx;
            void setSubmenuExpanded(idx !== null);
          }}
          onCycleMode={cycleMode}
          onSelectSlice={handleSelectSlice}
          onCancel={() => void hideOverlay()}
        />
      </div>
    </div>
  );
}
