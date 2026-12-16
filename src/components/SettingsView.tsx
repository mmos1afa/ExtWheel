import { useState, type KeyboardEvent } from "react";
import {
  Check,
  CircleDot,
  Keyboard,
  Play,
  RotateCcw,
  SlidersHorizontal,
  type LucideIcon,
} from "lucide-react";
import { ICON_MAP, RadialWheel } from "./RadialWheel";
import {
  getFilteredWheelContext,
  SLICE_CATALOG,
  WHEEL_MODES,
} from "../data/slices";
import { isTauriRuntime, useAppStore } from "../stores/useAppStore";
import type {
  SelectionProbeResult,
  SliceDefinition,
  SubOption,
  ThemeMode,
  WheelMode,
} from "../types/config";

type SettingsTab = "general" | "shortcuts" | "wheel" | "practice";

interface PracticeFile {
  id: string;
  name: string;
  meta: string;
  files: string[];
}

const PRACTICE_FILES: PracticeFile[] = [
  { id: "photo", name: "vacation_photo.png", meta: "2.4 MB", files: ["vacation_photo.png"] },
  {
    id: "photos_batch",
    name: "3 selected photos",
    meta: "Batch",
    files: ["photo_a.png", "photo_b.png", "photo_c.png"],
  },
  { id: "doc", name: "proposal.docx", meta: "340 KB", files: ["proposal.docx"] },
  { id: "report", name: "quarterly_report.pdf", meta: "1.8 MB", files: ["quarterly_report.pdf"] },
  { id: "assets", name: "project_assets/", meta: "Folder", files: ["project_assets/"] },
];

function formatRecordedShortcut(e: KeyboardEvent<HTMLButtonElement>): string | null {
  const ignoredKeys = new Set(["Control", "Shift", "Alt", "Meta", "CapsLock", "Tab"]);
  if (ignoredKeys.has(e.key)) return null;

  const parts: string[] = [];
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  if (e.metaKey) parts.push("Win");

  let keyLabel = e.key;
  if (keyLabel === " ") keyLabel = "Space";
  else if (keyLabel.length === 1) keyLabel = keyLabel.toUpperCase();

  if (parts.length === 0) return null;
  parts.push(keyLabel);
  return parts.join("+");
}

function Keycap({ label, isDark }: { label: string; isDark: boolean }) {
  return (
    <kbd
      className={`inline-flex min-w-[22px] items-center justify-center rounded-[4px] border px-1.5 py-0.5 font-sans text-[11px] font-medium leading-none shadow-[0_1px_0_rgba(0,0,0,0.08)] ${
        isDark
          ? "border-white/15 bg-[#2a2a2d] text-zinc-200"
          : "border-black/14 bg-[#f7f7f8] text-zinc-800"
      }`}
    >
      {label}
    </kbd>
  );
}

function KeycapCombo({ combo, isDark }: { combo: string; isDark: boolean }) {
  const tokens = combo.split("+").map((t) => t.trim()).filter(Boolean);
  return (
    <span className="inline-flex items-center gap-1">
      {tokens.map((tok, i) => (
        <span key={`${tok}-${i}`} className="inline-flex items-center gap-1">
          {i > 0 && (
            <span className={`text-[10.5px] ${isDark ? "text-zinc-500" : "text-zinc-400"}`}>
              +
            </span>
          )}
          <Keycap label={tok} isDark={isDark} />
        </span>
      ))}
    </span>
  );
}

function Win11Toggle({
  checked,
  onChange,
  isDark,
}: {
  checked: boolean;
  onChange: () => void;
  isDark: boolean;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      onClick={onChange}
      className={`relative h-[18px] w-9 shrink-0 rounded-full border transition-colors duration-150 active:scale-[0.96] ${
        checked
          ? isDark
            ? "border-[#38bdf8] bg-[#38bdf8]"
            : "border-[#0078d4] bg-[#0078d4]"
          : isDark
          ? "border-white/25 bg-transparent hover:border-white/40"
          : "border-black/30 bg-transparent hover:border-black/45"
      }`}
    >
      <span
        className={`block h-3 w-3 rounded-full transition-transform duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] ${
          checked
            ? isDark
              ? "translate-x-[19px] bg-[#09090b]"
              : "translate-x-[19px] bg-white"
            : isDark
            ? "translate-x-[2px] bg-zinc-400"
            : "translate-x-[2px] bg-zinc-600"
        }`}
      />
    </button>
  );
}

export function SettingsView({ resolvedTheme }: { resolvedTheme: "dark" | "light" }) {
  const {
    config,
    hooksPaused,
    saveStatus,
    errorMessage,
    updateConfig,
    toggleSlice,
    setModeSlicesEnabled,
    setHooksPaused,
    spawnOverlayPreview,
    probeSelection,
  } = useAppStore();

  const [activeTab, setActiveTab] = useState<SettingsTab>("general");
  const [wheelFilter, setWheelFilter] = useState<WheelMode>("convert");
  const [recordingShortcut, setRecordingShortcut] = useState(false);

  const [practiceMode, setPracticeMode] = useState<WheelMode>("convert");
  const [selectedFile, setSelectedFile] = useState<PracticeFile | null>(null);
  const [draggingFile, setDraggingFile] = useState<PracticeFile | null>(null);
  const [practiceLog, setPracticeLog] = useState<string[]>([]);
  const [probeResult, setProbeResult] = useState<SelectionProbeResult | null>(null);
  const [probing, setProbing] = useState(false);

  const isDark = resolvedTheme === "dark";
  const accentColor = isDark ? "#38bdf8" : "#0078d4";

  const navItems: { id: SettingsTab; label: string; icon: LucideIcon }[] = [
    { id: "general", label: "General", icon: SlidersHorizontal },
    { id: "shortcuts", label: "Shortcuts", icon: Keyboard },
    { id: "wheel", label: "Wheel", icon: CircleDot },
    { id: "practice", label: "Practice", icon: Play },
  ];

  const activePracticeFile = draggingFile ?? selectedFile;

  const handlePracticeAction = (slice: SliceDefinition, subOption?: SubOption) => {
    const targetFile = activePracticeFile ?? PRACTICE_FILES[0];
    const subText = subOption ? ` · ${subOption.label}` : "";
    const entry = `${targetFile.name} → ${slice.label}${subText}`;
    setPracticeLog((prev) => [entry, ...prev].slice(0, 5));
    setDraggingFile(null);
  };

  const filteredSlices = SLICE_CATALOG.filter((s) => s.mode === wheelFilter);
  const filteredIds = filteredSlices.map((s) => s.id);
  const enabledCount = filteredSlices.filter((s) => config.enabledSlices[s.id] !== false).length;

  const practiceCtx = getFilteredWheelContext(
    activePracticeFile ? activePracticeFile.files : [],
    config.enabledSlices
  );
  const effectivePracticeMode = practiceCtx.availableModes.includes(practiceMode)
    ? practiceMode
    : practiceCtx.initialMode;

  const canvasBg = isDark ? "bg-[#202020] text-zinc-100" : "bg-[#f3f3f3] text-zinc-900";
  const sidebarBg = isDark
    ? "border-white/8 bg-[#1c1c1c]"
    : "border-black/8 bg-[#ececec]";
  const cardCls = isDark
    ? "border-white/8 bg-[#2b2b2b]"
    : "border-black/8 bg-white shadow-[0_1px_2px_rgba(0,0,0,0.03)]";
  const divider = isDark ? "border-white/7" : "border-black/7";
  const mutedText = isDark ? "text-zinc-400" : "text-zinc-600";
  const sectionLabelCls = `mb-1.5 px-0.5 text-[11px] font-medium tracking-wide ${mutedText}`;
  const controlCls = isDark
    ? "border-white/12 bg-[#323232] text-zinc-100 hover:bg-[#3a3a3a] active:scale-[0.97]"
    : "border-black/12 bg-white text-zinc-900 hover:bg-zinc-50 active:scale-[0.97]";

  return (
    <div
      style={{ colorScheme: isDark ? "dark" : "light" }}
      className={`flex h-full w-full overflow-hidden text-[13px] ${canvasBg}`}
    >
      {/* Windows 11 Left Navigation Rail */}
      <aside className={`flex w-52 shrink-0 flex-col justify-between border-r p-3 ${sidebarBg}`}>
        <div>
          <div className="flex items-center justify-between px-2 py-2">
            <div className="flex items-center gap-2">
              <img src="/logo.png" alt="ExtWheel" className="h-[18px] w-[18px] shrink-0" />
              <span className="text-[13px] font-semibold tracking-tight">ExtWheel</span>
            </div>
            <span className={`text-[11px] tabular-nums ${mutedText}`}>0.1.0</span>
          </div>

          <nav className="mt-2.5 flex flex-col gap-0.5">
            {navItems.map((item) => {
              const active = activeTab === item.id;
              const NavIcon = item.icon;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => setActiveTab(item.id)}
                  className={`relative flex items-center gap-2.5 rounded-[6px] px-2.5 py-1.5 text-left text-[13px] transition duration-150 active:scale-[0.985] ${
                    active
                      ? isDark
                        ? "bg-white/8 font-medium text-white"
                        : "bg-black/6 font-medium text-zinc-950"
                      : isDark
                      ? "text-zinc-300 hover:bg-white/4"
                      : "text-zinc-700 hover:bg-black/4"
                  }`}
                >
                  {active && (
                    <span
                      className="absolute left-0 h-3.5 w-[3px] rounded-full"
                      style={{ backgroundColor: accentColor }}
                    />
                  )}
                  <NavIcon
                    size={15}
                    strokeWidth={1.75}
                    style={{
                      color: active ? accentColor : undefined,
                    }}
                    className={active ? "shrink-0" : `shrink-0 ${mutedText}`}
                  />
                  <span>{item.label}</span>
                </button>
              );
            })}
          </nav>
        </div>

        <div className={`border-t pt-2.5 ${divider}`}>
          <div className="flex items-center justify-between px-1.5 text-[11px]">
            <span className={`inline-flex items-center gap-1.5 ${mutedText}`}>
              <span
                className={`h-1.5 w-1.5 rounded-full ${
                  hooksPaused
                    ? "bg-amber-400"
                    : isDark
                    ? "bg-emerald-400"
                    : "bg-emerald-600"
                }`}
              />
              {hooksPaused ? "Paused" : "Active"}
            </span>
            <button
              type="button"
              onClick={() => void setHooksPaused(!hooksPaused)}
              className={`rounded-[5px] border px-2 py-0.5 text-[11px] font-medium transition ${controlCls}`}
            >
              {hooksPaused ? "Resume" : "Pause"}
            </button>
          </div>
        </div>
      </aside>

      {/* Main Content */}
      <main className="flex flex-1 flex-col overflow-y-auto px-7 py-6">
        <div
          className={`mx-auto w-full ${
            activeTab === "practice" ? "max-w-[820px]" : "max-w-[680px]"
          }`}
        >
          <div className="mb-4 flex items-center justify-between">
            <h1 className="text-[18px] font-semibold tracking-tight">
              {navItems.find((n) => n.id === activeTab)?.label}
            </h1>
            <div className="h-4 text-[11px]">
              {saveStatus === "saved" && (
                <span className={`inline-flex items-center gap-1 ${mutedText}`}>
                  <Check size={11} style={{ color: accentColor }} />
                  Saved
                </span>
              )}
              {errorMessage && <span className="text-rose-400">{errorMessage}</span>}
            </div>
          </div>

          {/* General */}
          {activeTab === "general" && (
            <div className="space-y-4">
              <div>
                <div className={sectionLabelCls}>Behavior & Appearance</div>
                <div className={`divide-y rounded-[6px] border ${cardCls} ${divider}`}>
                  <div className="flex min-h-[48px] items-center justify-between px-4 py-2.5">
                    <div>
                      <div className="text-[13px] font-medium">Launch on Windows startup</div>
                      <div className={`text-[11.5px] ${mutedText}`}>
                        Start minimized in the system tray when signing in.
                      </div>
                    </div>
                    <Win11Toggle
                      checked={config.launchOnStartup}
                      isDark={isDark}
                      onChange={() =>
                        void updateConfig({ launchOnStartup: !config.launchOnStartup })
                      }
                    />
                  </div>

                  <div className="flex min-h-[48px] items-center justify-between px-4 py-2.5">
                    <div>
                      <div className="text-[13px] font-medium">App theme</div>
                      <div className={`text-[11.5px] ${mutedText}`}>
                        Appearance for Settings, radial wheel, rename prompt, and notifications.
                      </div>
                    </div>
                    <div
                      className={`flex rounded-[6px] border p-0.5 ${
                        isDark ? "border-white/10 bg-[#202020]" : "border-black/10 bg-[#f3f3f3]"
                      }`}
                    >
                      {(
                        [
                          { id: "system", label: "System" },
                          { id: "dark", label: "Dark" },
                          { id: "light", label: "Light" },
                        ] as { id: ThemeMode; label: string }[]
                      ).map((opt) => {
                        const active = config.theme === opt.id;
                        return (
                          <button
                            key={opt.id}
                            type="button"
                            onClick={() => void updateConfig({ theme: opt.id })}
                            className={`rounded-[4px] px-2.5 py-1 text-[11.5px] font-medium transition duration-150 active:scale-[0.97] ${
                              active
                                ? isDark
                                  ? "bg-[#383838] text-white"
                                  : "bg-white text-zinc-950 shadow-2xs"
                                : isDark
                                ? "text-zinc-400 hover:text-zinc-200"
                                : "text-zinc-600 hover:text-zinc-900"
                            }`}
                          >
                            {opt.label}
                          </button>
                        );
                      })}
                    </div>
                  </div>

                  <div className="px-4 py-3">
                    <div className="flex items-center justify-between">
                      <div>
                        <div className="text-[13px] font-medium">Notification duration</div>
                        <div className={`text-[11.5px] ${mutedText}`}>
                          Seconds before action toasts auto-dismiss.
                        </div>
                      </div>
                      <span
                        className={`rounded-[4px] border px-1.5 py-0.5 text-[11.5px] font-medium tabular-nums ${
                          isDark
                            ? "border-white/10 bg-white/5 text-zinc-200"
                            : "border-black/10 bg-black/4 text-zinc-800"
                        }`}
                      >
                        {(config.toastDurationMs / 1000).toFixed(0)}s
                      </span>
                    </div>
                    <div className="mt-2.5 flex items-center gap-2.5">
                      <span className={`text-[10.5px] tabular-nums ${mutedText}`}>3s</span>
                      <input
                        type="range"
                        min={3000}
                        max={12000}
                        step={1000}
                        value={config.toastDurationMs}
                        onChange={(e) =>
                          void updateConfig({ toastDurationMs: Number(e.target.value) })
                        }
                        className="win11-slider"
                      />
                      <span className={`text-[10.5px] tabular-nums ${mutedText}`}>12s</span>
                    </div>
                  </div>
                </div>
              </div>

              <div>
                <div className={sectionLabelCls}>System</div>
                <div className={`divide-y rounded-[6px] border ${cardCls} ${divider}`}>
                  <div className="flex min-h-[48px] items-center justify-between px-4 py-2.5">
                    <div>
                      <div className="text-[13px] font-medium">Background hooks</div>
                      <div className={`text-[11.5px] ${mutedText}`}>
                        Monitor Drag + Shift and global shortcut triggers.
                      </div>
                    </div>
                    <Win11Toggle
                      checked={!hooksPaused}
                      isDark={isDark}
                      onChange={() => void setHooksPaused(!hooksPaused)}
                    />
                  </div>

                  <div className="flex min-h-[44px] items-center justify-between px-4 py-2 text-[11.5px]">
                    <span className={mutedText}>Config location</span>
                    <span className="font-mono opacity-85">%APPDATA%\ExtWheel\config.json</span>
                  </div>
                </div>
              </div>
            </div>
          )}

          {/* Shortcuts */}
          {activeTab === "shortcuts" && (
            <div className="space-y-4">
              <div>
                <div className={sectionLabelCls}>Global Trigger</div>
                <div className={`divide-y rounded-[6px] border ${cardCls} ${divider}`}>
                  <div className="flex min-h-[54px] items-center justify-between gap-4 px-4 py-2.5">
                    <div>
                      <div className="text-[13px] font-medium">Global click-mode shortcut</div>
                      <div className={`text-[11.5px] ${mutedText}`}>
                        Open the wheel for selected Explorer files, copied files, or clipboard images.
                      </div>
                    </div>
                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        onClick={() => setRecordingShortcut((r) => !r)}
                        onBlur={() => setRecordingShortcut(false)}
                        onKeyDown={(e) => {
                          if (!recordingShortcut) return;
                          e.preventDefault();
                          if (e.key === "Escape") {
                            setRecordingShortcut(false);
                            return;
                          }
                          const formatted = formatRecordedShortcut(e);
                          if (formatted) {
                            setRecordingShortcut(false);
                            void updateConfig({ globalShortcut: formatted });
                          }
                        }}
                        className={`min-w-[144px] rounded-[6px] border px-2.5 py-1 text-[11.5px] font-medium transition ${
                          recordingShortcut
                            ? isDark
                              ? "border-[#38bdf8] bg-[#38bdf8]/12 text-white"
                              : "border-[#0078d4] bg-[#0078d4]/8 text-zinc-950"
                            : controlCls
                        }`}
                      >
                        {recordingShortcut ? (
                          "Press shortcut…"
                        ) : (
                          <KeycapCombo combo={config.globalShortcut} isDark={isDark} />
                        )}
                      </button>
                      <button
                        type="button"
                        title="Reset to Ctrl+Alt+Space"
                        onClick={() => {
                          setRecordingShortcut(false);
                          void updateConfig({ globalShortcut: "Ctrl+Alt+Space" });
                        }}
                        className={`flex items-center gap-1 rounded-[6px] border px-2.5 py-1.5 text-[11.5px] transition ${controlCls}`}
                      >
                        <RotateCcw size={11} />
                        Reset
                      </button>
                    </div>
                  </div>
                </div>
              </div>

              <div>
                <div className={sectionLabelCls}>Wheel Controls</div>
                <div className={`divide-y rounded-[6px] border ${cardCls} ${divider}`}>
                  <div className="flex min-h-[46px] items-center justify-between px-4 py-2">
                    <span className={mutedText}>Open wheel while dragging</span>
                    <KeycapCombo combo="Drag+Shift" isDark={isDark} />
                  </div>

                  <div className="flex min-h-[46px] items-center justify-between px-4 py-2">
                    <span className={mutedText}>Cycle wheel modes</span>
                    <Keycap label="Shift" isDark={isDark} />
                  </div>

                  <div className="flex min-h-[46px] items-center justify-between px-4 py-2">
                    <span className={mutedText}>Dismiss wheel</span>
                    <span className="inline-flex items-center gap-1.5 text-[11.5px]">
                      <Keycap label="Esc" isDark={isDark} />
                      <span className={mutedText}>or Right-click / Center Hub</span>
                    </span>
                  </div>
                </div>
              </div>
            </div>
          )}

          {/* Wheel */}
          {activeTab === "wheel" && (
            <div className="flex flex-col gap-3">
              <div className="flex items-center justify-between">
                <div
                  className={`flex rounded-[6px] border p-0.5 ${
                    isDark ? "border-white/10 bg-[#2b2b2b]" : "border-black/10 bg-white"
                  }`}
                >
                  {WHEEL_MODES.map((m) => (
                    <button
                      key={m.id}
                      type="button"
                      onClick={() => setWheelFilter(m.id)}
                      className={`rounded-[4px] px-3 py-1 text-[12px] font-medium transition duration-150 active:scale-[0.97] ${
                        wheelFilter === m.id
                          ? isDark
                            ? "bg-[#3b3b3b] text-white"
                            : "bg-[#f0f0f0] text-zinc-950"
                          : mutedText
                      }`}
                    >
                      {m.label}
                    </button>
                  ))}
                </div>

                <div className="flex items-center gap-2.5">
                  <span className={`text-[11.5px] tabular-nums ${mutedText}`}>
                    {enabledCount} / {filteredSlices.length} enabled
                  </span>
                  <button
                    type="button"
                    onClick={() => void setModeSlicesEnabled(filteredIds, true)}
                    className={`rounded-[6px] border px-2.5 py-1 text-[11.5px] font-medium transition ${controlCls}`}
                  >
                    Enable all
                  </button>
                </div>
              </div>

              <div className={`divide-y rounded-[6px] border ${cardCls} ${divider}`}>
                {filteredSlices.map((slice) => {
                  const enabled = config.enabledSlices[slice.id] !== false;
                  const SliceIcon = ICON_MAP[slice.icon];
                  return (
                    <div
                      key={slice.id}
                      className={`flex min-h-[48px] items-center justify-between gap-4 px-4 py-2 transition-opacity ${
                        enabled ? "" : "opacity-55"
                      }`}
                    >
                      <div className="flex min-w-0 items-center gap-3">
                        <div
                          className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-[5px] border ${
                            isDark
                              ? "border-white/10 bg-white/4 text-zinc-300"
                              : "border-black/10 bg-black/3 text-zinc-700"
                          }`}
                        >
                          <SliceIcon size={14} strokeWidth={1.75} />
                        </div>
                        <div className="min-w-0">
                          <div className="text-[13px] font-medium">{slice.label}</div>
                          <div className={`truncate text-[11.5px] ${mutedText}`}>
                            {slice.description}
                            {slice.subOptions &&
                              ` (${slice.subOptions.map((s) => s.label).join(" · ")})`}
                          </div>
                        </div>
                      </div>
                      <Win11Toggle
                        checked={enabled}
                        isDark={isDark}
                        onChange={() => void toggleSlice(slice.id)}
                      />
                    </div>
                  );
                })}
              </div>
            </div>
          )}

          {/* Practice */}
          {activeTab === "practice" && (
            <div className="grid grid-cols-1 gap-4 lg:grid-cols-12">
              <div className="flex flex-col gap-3 lg:col-span-5">
                <div>
                  <div className={sectionLabelCls}>Sample Inputs (Click or Drag)</div>
                  <div className={`divide-y rounded-[6px] border ${cardCls} ${divider}`}>
                    {PRACTICE_FILES.map((file) => {
                      const isSelected = activePracticeFile?.id === file.id;
                      return (
                        <div
                          key={file.id}
                          draggable
                          onClick={() => {
                            if (selectedFile?.id === file.id) {
                              setSelectedFile(null);
                            } else {
                              setSelectedFile(file);
                              const ctx = getFilteredWheelContext(
                                file.files,
                                config.enabledSlices
                              );
                              setPracticeMode(ctx.initialMode);
                            }
                          }}
                          onDragStart={() => {
                            setDraggingFile(file);
                            setSelectedFile(file);
                            const ctx = getFilteredWheelContext(
                              file.files,
                              config.enabledSlices
                            );
                            setPracticeMode(ctx.initialMode);
                          }}
                          onDragEnd={() => setDraggingFile(null)}
                          className={`flex min-h-[40px] cursor-pointer items-center justify-between border-l-2 px-3.5 py-1.5 text-[12px] transition ${
                            isSelected
                              ? isDark
                                ? "border-l-[#38bdf8] bg-[#38bdf8]/8"
                                : "border-l-[#0078d4] bg-[#0078d4]/6"
                              : isDark
                              ? "border-l-transparent hover:bg-white/4"
                              : "border-l-transparent hover:bg-black/3"
                          }`}
                        >
                          <span className="font-medium">{file.name}</span>
                          <span className={`text-[11px] tabular-nums ${mutedText}`}>
                            {file.meta}
                          </span>
                        </div>
                      );
                    })}
                  </div>
                </div>

                <div className="flex gap-2">
                  <button
                    type="button"
                    onClick={() => void spawnOverlayPreview()}
                    className={`flex-1 rounded-[6px] px-3 py-1.5 text-[12px] font-medium transition duration-150 active:scale-[0.97] ${
                      isDark
                        ? "bg-[#38bdf8] text-[#09090b] hover:bg-[#5ccbfa]"
                        : "bg-[#0078d4] text-white hover:bg-[#106ebe]"
                    }`}
                  >
                    Preview Overlay
                  </button>
                  <button
                    type="button"
                    disabled={probing || !isTauriRuntime()}
                    onClick={async () => {
                      setProbing(true);
                      const result = await probeSelection();
                      setProbeResult(result);
                      setProbing(false);
                    }}
                    className={`rounded-[6px] border px-3 py-1.5 text-[12px] font-medium transition disabled:opacity-50 ${controlCls}`}
                  >
                    {probing ? "…" : "Probe State"}
                  </button>
                </div>

                {probeResult && (
                  <div
                    className={`space-y-1 rounded-[6px] border p-3 font-mono text-[11px] tabular-nums ${cardCls}`}
                  >
                    <div className="flex justify-between">
                      <span className={mutedText}>DPI</span>
                      <span>
                        {probeResult.monitor.dpiX} ({Math.round(probeResult.monitor.scaleFactor * 100)}%)
                      </span>
                    </div>
                    <div className="flex justify-between">
                      <span className={mutedText}>Cursor</span>
                      <span>
                        {probeResult.monitor.cursorX}, {probeResult.monitor.cursorY}
                      </span>
                    </div>
                    <div className="flex justify-between">
                      <span className={mutedText}>Selection</span>
                      <span>
                        {probeResult.selection.sourceKind === "files"
                          ? `${probeResult.selection.files.length} file(s)`
                          : probeResult.selection.sourceKind === "clipboard_image"
                          ? "clipboard image"
                          : "none"}
                      </span>
                    </div>
                  </div>
                )}

                {practiceLog.length > 0 && (
                  <div className={`space-y-1 rounded-[6px] border p-3 text-[11.5px] ${cardCls}`}>
                    {practiceLog.map((line, i) => (
                      <div
                        key={`${line}-${i}`}
                        className={`truncate ${i === 0 ? "font-medium" : mutedText}`}
                      >
                        {line}
                      </div>
                    ))}
                  </div>
                )}
              </div>

              <div
                style={{
                  backgroundImage: isDark
                    ? "radial-gradient(rgba(255,255,255,0.06) 1px, transparent 1px)"
                    : "radial-gradient(rgba(0,0,0,0.07) 1px, transparent 1px)",
                  backgroundSize: "16px 16px",
                }}
                className={`flex flex-col items-center justify-center rounded-[6px] border py-3 lg:col-span-7 ${cardCls}`}
              >
                <div className="flex items-center gap-1">
                  {WHEEL_MODES.filter((m) =>
                    practiceCtx.availableModes.includes(m.id)
                  ).map((m) => (
                    <button
                      key={m.id}
                      type="button"
                      onClick={() => setPracticeMode(m.id)}
                      className={`rounded-[5px] px-2.5 py-1 text-[11.5px] font-medium transition duration-150 active:scale-[0.97] ${
                        effectivePracticeMode === m.id
                          ? isDark
                            ? "bg-white/12 text-white"
                            : "bg-black/8 text-zinc-950"
                          : mutedText
                      }`}
                    >
                      {m.label}
                    </button>
                  ))}
                </div>

                <div className="origin-center scale-[0.82]">
                  <RadialWheel
                    mode={effectivePracticeMode}
                    enabledSlices={config.enabledSlices}
                    slicesOverride={practiceCtx.slicesByMode[effectivePracticeMode]}
                    availableModes={practiceCtx.availableModes}
                    isDark={isDark}
                    cancelOnCenterClick={false}
                    onCycleMode={() => {
                      const modes = practiceCtx.availableModes;
                      if (modes.length <= 1) return;
                      const idx = modes.indexOf(effectivePracticeMode);
                      setPracticeMode(modes[(idx + 1) % modes.length]);
                    }}
                    onSelectSlice={(slice, sub) => handlePracticeAction(slice, sub)}
                  />
                </div>
              </div>
            </div>
          )}
        </div>
      </main>
    </div>
  );
}
