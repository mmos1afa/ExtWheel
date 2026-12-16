import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { motion, AnimatePresence } from "framer-motion";
import { AlertCircle, Check, FolderOpen, Info, Loader2, Undo2, X } from "lucide-react";
import { isTauriRuntime, useAppStore } from "../stores/useAppStore";
import type { ToastPayload } from "../types/config";

export function ToastView({ resolvedTheme }: { resolvedTheme: "dark" | "light" }) {
  const { hideToast, undoAction, showInFolder } = useAppStore();
  const [toast, setToast] = useState<ToastPayload | null>(null);
  const [undoneMessage, setUndoneMessage] = useState<string | null>(null);
  const [undoBusy, setUndoBusy] = useState(false);
  const [isHovered, setIsHovered] = useState(false);

  const remainingMsRef = useRef<number>(6000);
  const lastStartRef = useRef<number>(0);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const isDark = resolvedTheme === "dark";

  useEffect(() => {
    document.documentElement.classList.add("overlay-mode");
    return () => {
      document.documentElement.classList.remove("overlay-mode");
    };
  }, []);

  const clearCountdown = () => {
    if (timerRef.current) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  };

  const dismiss = () => {
    clearCountdown();
    setToast(null);
    void hideToast();
  };

  useEffect(() => {
    if (!isTauriRuntime()) return;

    let cancelled = false;
    let unlisten: (() => void) | undefined;
    void listen<ToastPayload>("toast-show", (event) => {
      const payload = event.payload;
      setUndoneMessage(null);
      setUndoBusy(false);
      remainingMsRef.current = payload.durationMs || 6000;
      setToast(payload);
    }).then((fn) => {
      if (cancelled) {
        fn();
      } else {
        unlisten = fn;
      }
    });

    return () => {
      cancelled = true;
      clearCountdown();
      if (unlisten) unlisten();
    };
  }, []);

  useEffect(() => {
    clearCountdown();
    if (!toast || toast.pending || isHovered) return;

    const ms = Math.max(remainingMsRef.current, 600);
    lastStartRef.current = Date.now();
    timerRef.current = setTimeout(() => {
      dismiss();
    }, ms);

    return () => {
      clearCountdown();
    };
  }, [toast, isHovered]);

  const handleMouseEnter = () => {
    if (lastStartRef.current > 0) {
      const elapsed = Date.now() - lastStartRef.current;
      remainingMsRef.current = Math.max(800, remainingMsRef.current - elapsed);
    }
    setIsHovered(true);
  };

  const handleMouseLeave = () => {
    setIsHovered(false);
  };

  const handleUndo = async () => {
    if (
      !toast ||
      undoBusy ||
      undoneMessage !== null ||
      (toast.undoId == null && toast.createdPaths.length === 0)
    ) {
      return;
    }
    setUndoBusy(true);
    try {
      const msg = await undoAction(toast.undoId, toast.createdPaths);
      setUndoneMessage(msg || "Undone");
      setTimeout(() => {
        dismiss();
      }, 900);
    } catch (err) {
      setToast({
        ...toast,
        success: false,
        title: "Undo failed",
        subtitle: err instanceof Error ? err.message : String(err),
        canUndo: false,
      });
    } finally {
      setUndoBusy(false);
    }
  };

  const handleShowInFolder = async () => {
    if (!toast?.primaryPath) return;
    await showInFolder(toast.primaryPath);
    dismiss();
  };

  const divider = isDark ? "border-white/8" : "border-black/8";
  const actionBtnCls = isDark
    ? "border-white/12 bg-white/5 text-zinc-200 hover:bg-white/10"
    : "border-black/12 bg-black/3 text-zinc-800 hover:bg-black/7";

  return (
    <div className="flex h-full w-full items-end justify-end bg-transparent p-1.5">
      <AnimatePresence>
        {toast && (
          <motion.div
            key={`${toast.title}-${toast.subtitle}`}
            initial={{ opacity: 0, y: 8 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: 4 }}
            transition={{ duration: 0.12 }}
            onMouseEnter={handleMouseEnter}
            onMouseLeave={handleMouseLeave}
            className={`w-full rounded-[8px] border px-3 py-2.5 ${
              isDark
                ? "border-white/10 bg-[#202022] text-zinc-100 shadow-[0_8px_24px_rgba(0,0,0,0.45)]"
                : "border-black/10 bg-[#fbfbfb] text-zinc-900 shadow-[0_6px_18px_rgba(0,0,0,0.12)]"
            }`}
          >
            <div className="flex items-start justify-between gap-2">
              <div className="flex min-w-0 items-center gap-2.5">
                <div
                  className={`flex h-6 w-6 shrink-0 items-center justify-center rounded-[5px] border ${
                    toast.success
                      ? isDark
                        ? "border-white/10 bg-white/4 text-zinc-200"
                        : "border-black/10 bg-black/4 text-zinc-800"
                      : "border-rose-500/30 bg-rose-500/10 text-rose-400"
                  }`}
                >
                  {toast.pending ? (
                    <Loader2 size={13} strokeWidth={1.75} className="animate-spin" />
                  ) : toast.kind === "info" ? (
                    <Info size={13} strokeWidth={1.75} />
                  ) : toast.success ? (
                    <Check size={13} strokeWidth={1.75} />
                  ) : (
                    <AlertCircle size={13} strokeWidth={1.75} />
                  )}
                </div>

                <div className="min-w-0">
                  <div className="truncate text-[12.5px] font-medium leading-tight">
                    {undoneMessage ?? toast.title}
                  </div>
                  <div
                    className={`mt-0.5 truncate text-[11px] leading-tight tabular-nums ${
                      isDark ? "text-zinc-400" : "text-zinc-500"
                    }`}
                  >
                    {toast.subtitle}
                  </div>
                </div>
              </div>

              <button
                type="button"
                onClick={dismiss}
                aria-label="Dismiss notification"
                className={`rounded-[4px] p-1 transition ${
                  isDark
                    ? "text-zinc-400 hover:bg-white/8 hover:text-zinc-100"
                    : "text-zinc-500 hover:bg-black/6 hover:text-zinc-900"
                }`}
              >
                <X size={12} />
              </button>
            </div>

            {toast.success &&
              !toast.pending &&
              undoneMessage === null &&
              (toast.canUndo || toast.canReveal) && (
                <div className={`mt-2 flex items-center gap-1.5 border-t pt-2 ${divider}`}>
                  {toast.canUndo &&
                    (toast.undoId != null || toast.createdPaths.length > 0) && (
                  <button
                    type="button"
                    disabled={undoBusy}
                    onClick={() => void handleUndo()}
                    className={`flex items-center gap-1.5 rounded-[5px] border px-2 py-0.5 text-[11px] font-medium transition disabled:opacity-50 ${actionBtnCls}`}
                  >
                    <Undo2 size={11} strokeWidth={1.75} />
                    {undoBusy ? "Undoing…" : "Undo"}
                  </button>
                )}

                {toast.canReveal && toast.primaryPath && (
                  <button
                    type="button"
                    onClick={() => void handleShowInFolder()}
                    className={`flex items-center gap-1.5 rounded-[5px] border px-2 py-0.5 text-[11px] font-medium transition ${actionBtnCls}`}
                  >
                    <FolderOpen size={11} strokeWidth={1.75} />
                    Show in Folder
                  </button>
                )}
              </div>
            )}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
