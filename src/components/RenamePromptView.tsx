import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { listen } from "@tauri-apps/api/event";
import { motion } from "framer-motion";
import { ArrowRight, Pencil, X } from "lucide-react";
import { isTauriRuntime, useAppStore } from "../stores/useAppStore";
import type { RenameOpenedPayload, RenameSubmitMode } from "../types/config";

function sanitizePreviewBase(raw: string): string {
  return raw
    .replace(/[<>:"/\\|?*\x00-\x1f]/g, "")
    .trim()
    .replace(/\.+$/g, "")
    .trim();
}

function isReservedWindowsName(name: string): boolean {
  return /^(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])$/i.test(name);
}

function slugifySegment(input: string): string {
  const out = input
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return out || "item";
}

function splitFileName(fullPath: string): {
  rawName: string;
  stem: string;
  ext: string;
  looksLikeFolder: boolean;
} {
  const trimmed = fullPath.replace(/[\\/]+$/, "");
  const rawName = trimmed.split(/[\\/]/).pop() || "item";
  const trailingSlash = fullPath.endsWith("/") || fullPath.endsWith("\\");
  const dot = rawName.lastIndexOf(".");
  if (trailingSlash || dot <= 0) {
    return { rawName, stem: rawName, ext: "", looksLikeFolder: trailingSlash };
  }
  return {
    rawName,
    stem: rawName.slice(0, dot),
    ext: rawName.slice(dot + 1),
    looksLikeFolder: false,
  };
}

function todayPrefix(): string {
  const now = new Date();
  const y = now.getFullYear();
  const m = String(now.getMonth() + 1).padStart(2, "0");
  const d = String(now.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}

interface PreviewEntry {
  oldName: string;
  newName: string;
  isPlaceholder: boolean;
}

function buildPreviewEntries(
  files: string[],
  baseName: string,
  hoveredPreset: Exclude<RenameSubmitMode, "custom"> | null
): PreviewEntry[] {
  const sanitized = sanitizePreviewBase(baseName);
  const validCustom = sanitized.length > 0 && !isReservedWindowsName(sanitized);
  const padWidth = Math.max(2, String(files.length).length);
  const dateStr = todayPrefix();

  return files.slice(0, 3).map((file, idx) => {
    const { rawName, stem, ext } = splitFileName(file);
    const joinExt = (nextStem: string, nextExt = ext) =>
      nextExt ? `${nextStem}.${nextExt}` : nextStem;

    if (hoveredPreset === "date_prefix") {
      return {
        oldName: rawName,
        newName: joinExt(`${dateStr}_${stem}`),
        isPlaceholder: false,
      };
    }

    if (hoveredPreset === "slug") {
      return {
        oldName: rawName,
        newName: joinExt(slugifySegment(stem), ext.toLowerCase()),
        isPlaceholder: false,
      };
    }

    if (validCustom) {
      const nextStem =
        files.length === 1
          ? sanitized
          : `${sanitized}_${String(idx + 1).padStart(padWidth, "0")}`;
      return {
        oldName: rawName,
        newName: joinExt(nextStem),
        isPlaceholder: false,
      };
    }

    const sampleStem =
      files.length === 1
        ? "renamed_item"
        : `vacation_${String(idx + 1).padStart(padWidth, "0")}`;
    return {
      oldName: rawName,
      newName: joinExt(sampleStem),
      isPlaceholder: true,
    };
  });
}

export function RenamePromptView({ resolvedTheme }: { resolvedTheme: "dark" | "light" }) {
  const { getPendingRenamePaths, submitRename, hideRenamePrompt } = useAppStore();
  const [files, setFiles] = useState<string[]>([]);
  const [baseName, setBaseName] = useState("");
  const [hoveredPreset, setHoveredPreset] = useState<Exclude<RenameSubmitMode, "custom"> | null>(
    null
  );
  const [submitting, setSubmitting] = useState(false);

  const inputRef = useRef<HTMLInputElement | null>(null);
  const lastPathsKeyRef = useRef<string>("");
  const isDark = resolvedTheme === "dark";

  useEffect(() => {
    document.documentElement.classList.add("overlay-mode");
    return () => {
      document.documentElement.classList.remove("overlay-mode");
    };
  }, []);

  const focusInput = useCallback(() => {
    requestAnimationFrame(() => {
      inputRef.current?.focus();
      inputRef.current?.select();
    });
    setTimeout(() => {
      inputRef.current?.focus();
    }, 65);
  }, []);

  const applyNewSessionPaths = useCallback(
    (incoming: string[], forceReset: boolean) => {
      const key = incoming.join("\0");
      if (forceReset || key !== lastPathsKeyRef.current) {
        lastPathsKeyRef.current = key;
        setFiles(incoming);
        setBaseName("");
        setHoveredPreset(null);
        setSubmitting(false);
        focusInput();
      } else {
        focusInput();
      }
    },
    [focusInput]
  );

  const syncPendingPaths = useCallback(async () => {
    const pending = await getPendingRenamePaths();
    if (pending.length > 0) {
      applyNewSessionPaths(pending, false);
    }
  }, [applyNewSessionPaths, getPendingRenamePaths]);

  useEffect(() => {
    if (!isTauriRuntime()) return;

    void syncPendingPaths();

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
      listen<RenameOpenedPayload>("rename-opened", (event) => {
        applyNewSessionPaths(event.payload?.files ?? [], true);
      })
    );

    register(
      listen("rename-closed", () => {
        lastPathsKeyRef.current = "";
        setFiles([]);
        setBaseName("");
        setSubmitting(false);
        setHoveredPreset(null);
      })
    );

    const onWindowFocus = () => {
      void syncPendingPaths();
    };
    window.addEventListener("focus", onWindowFocus);

    return () => {
      cancelled = true;
      window.removeEventListener("focus", onWindowFocus);
      for (const fn of cleanups) fn();
    };
  }, [applyNewSessionPaths, syncPendingPaths]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        void hideRenamePrompt();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [hideRenamePrompt]);

  const sanitizedCustom = useMemo(() => sanitizePreviewBase(baseName), [baseName]);
  const canSubmitCustom =
    !submitting &&
    files.length > 0 &&
    sanitizedCustom.length > 0 &&
    !isReservedWindowsName(sanitizedCustom);

  const previews = useMemo(
    () => buildPreviewEntries(files, baseName, hoveredPreset),
    [files, baseName, hoveredPreset]
  );

  const handleSubmitCustom = (e: FormEvent) => {
    e.preventDefault();
    if (!canSubmitCustom) return;
    setSubmitting(true);
    void submitRename({
      files,
      mode: "custom",
      customName: sanitizedCustom,
    });
  };

  const handlePresetClick = (mode: Exclude<RenameSubmitMode, "custom">) => {
    if (submitting || files.length === 0) return;
    setSubmitting(true);
    void submitRename({ files, mode, customName: null });
  };

  const divider = isDark ? "border-white/8" : "border-black/8";
  const mutedText = isDark ? "text-zinc-400" : "text-zinc-500";
  const presetBtnCls = isDark
    ? "border-white/12 bg-white/5 text-zinc-200 hover:bg-white/10"
    : "border-black/12 bg-black/3 text-zinc-800 hover:bg-black/7";

  return (
    <div
      style={{ colorScheme: isDark ? "dark" : "light" }}
      className="flex h-full w-full items-center justify-center bg-transparent p-1.5"
    >
      <motion.form
        initial={{ opacity: 0, scale: 0.97 }}
        animate={{ opacity: 1, scale: 1 }}
        transition={{ duration: 0.12 }}
        onSubmit={handleSubmitCustom}
        className={`flex h-full w-full flex-col justify-between rounded-[8px] border px-3.5 py-3 ${
          isDark
            ? "border-white/12 bg-[#202022] text-zinc-100 shadow-[0_12px_32px_rgba(0,0,0,0.52)]"
            : "border-black/12 bg-[#fbfbfb] text-zinc-900 shadow-[0_10px_28px_rgba(0,0,0,0.14)]"
        }`}
      >
        {/* Header */}
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <div
              className={`flex h-5 w-5 items-center justify-center rounded-[5px] border ${
                isDark
                  ? "border-white/10 bg-white/4 text-zinc-200"
                  : "border-black/10 bg-black/4 text-zinc-800"
              }`}
            >
              <Pencil size={11} strokeWidth={1.75} />
            </div>
            <span className="text-[12.5px] font-medium tracking-tight">
              {files.length === 1 ? "Rename item" : `Rename ${files.length} items`}
            </span>
          </div>

          <button
            type="button"
            onClick={() => void hideRenamePrompt()}
            aria-label="Cancel rename"
            className={`rounded-[4px] p-1 transition ${
              isDark
                ? "text-zinc-400 hover:bg-white/8 hover:text-zinc-100"
                : "text-zinc-500 hover:bg-black/6 hover:text-zinc-900"
            }`}
          >
            <X size={12} />
          </button>
        </div>

        {/* Input Row */}
        <div className="mt-2 flex items-center gap-1.5">
          <input
            ref={inputRef}
            type="text"
            value={baseName}
            onChange={(e) => setBaseName(e.target.value)}
            placeholder={
              files.length > 1 ? "Base name (e.g. vacation)" : "New name"
            }
            spellCheck={false}
            autoComplete="off"
            style={{ colorScheme: isDark ? "dark" : "light" }}
            className={`h-8 min-w-0 flex-1 rounded-[6px] border px-2.5 text-[12.5px] outline-none transition ${
              isDark
                ? "border-white/14 bg-[#18181a] text-zinc-100 placeholder:text-zinc-500 focus:border-zinc-300"
                : "border-black/15 bg-white text-zinc-900 placeholder:text-zinc-400 focus:border-zinc-900"
            }`}
          />
          <button
            type="submit"
            disabled={!canSubmitCustom}
            className={`h-8 shrink-0 rounded-[6px] px-3 text-[12px] font-medium transition disabled:opacity-40 ${
              isDark
                ? "bg-zinc-100 text-zinc-950 hover:bg-white"
                : "bg-zinc-900 text-white hover:bg-zinc-800"
            }`}
          >
            Rename
          </button>
        </div>

        {/* Live Preview */}
        <div
          className={`mt-2 flex-1 overflow-hidden rounded-[6px] border px-2.5 py-2 ${
            isDark
              ? "border-white/8 bg-[#18181a] text-zinc-100"
              : "border-black/8 bg-[#f3f3f4] text-zinc-900"
          }`}
        >
          {previews.length === 0 ? (
            <div className={`text-[11px] ${mutedText}`}>No items selected</div>
          ) : (
            <div className="space-y-1 text-[11px] tabular-nums leading-tight">
              {previews.map((item, idx) => (
                <div key={`${item.oldName}-${idx}`} className="flex items-center gap-1.5">
                  <span className={`max-w-[44%] truncate ${mutedText}`}>
                    {item.oldName}
                  </span>
                  <ArrowRight size={10} className={`shrink-0 ${mutedText}`} />
                  <span
                    className={`min-w-0 flex-1 truncate font-medium ${
                      item.isPlaceholder ? mutedText : ""
                    }`}
                  >
                    {item.newName}
                  </span>
                </div>
              ))}
              {files.length > 3 && (
                <div className={`pt-0.5 text-[10.5px] ${mutedText}`}>
                  +{files.length - 3} more item{files.length - 3 === 1 ? "" : "s"}
                </div>
              )}
            </div>
          )}
        </div>

        {/* Quick Presets + Hints */}
        <div className={`mt-2 flex items-center justify-between gap-2 border-t pt-2 ${divider}`}>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              disabled={submitting || files.length === 0}
              onMouseEnter={() => setHoveredPreset("date_prefix")}
              onMouseLeave={() => setHoveredPreset(null)}
              onClick={() => handlePresetClick("date_prefix")}
              className={`rounded-[5px] border px-2 py-0.5 text-[11px] font-medium transition disabled:opacity-45 ${presetBtnCls}`}
            >
              Date Prefix
            </button>
            <button
              type="button"
              disabled={submitting || files.length === 0}
              onMouseEnter={() => setHoveredPreset("slug")}
              onMouseLeave={() => setHoveredPreset(null)}
              onClick={() => handlePresetClick("slug")}
              className={`rounded-[5px] border px-2 py-0.5 text-[11px] font-medium transition disabled:opacity-45 ${presetBtnCls}`}
            >
              Lowercase / Slug
            </button>
          </div>

          <div className={`flex items-center gap-2 text-[10.5px] ${mutedText}`}>
            <span>Enter</span>
            <span>·</span>
            <span>Esc</span>
          </div>
        </div>
      </motion.form>
    </div>
  );
}
