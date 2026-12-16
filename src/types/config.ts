export type ThemeMode = "system" | "dark" | "light";

export type WheelMode = "convert" | "tools" | "actions";

export type FileContextKind = "images" | "word" | "pdf" | "other" | "none";

export interface SubOption {
  id: string;
  label: string;
  shortLabel?: string;
}

export type SliceIconName =
  | "Image"
  | "FileImage"
  | "Sparkles"
  | "AppWindow"
  | "FileText"
  | "Files"
  | "Scissors"
  | "Minimize2"
  | "Maximize2"
  | "RotateCw"
  | "ShieldOff"
  | "Archive"
  | "Copy"
  | "ClipboardImage"
  | "ScanText"
  | "Pencil"
  | "FolderPlus"
  | "Monitor";

export type RenameSubmitMode = "custom" | "date_prefix" | "slug";

export interface RenameOpenedPayload {
  files: string[];
}

export interface SliceDefinition {
  id: string;
  mode: WheelMode;
  label: string;
  shortLabel: string;
  description: string;
  icon: SliceIconName;
  subOptions?: SubOption[];
}

export interface AppConfig {
  launchOnStartup: boolean;
  theme: ThemeMode;
  toastDurationMs: number;
  globalShortcut: string;
  enabledSlices: Record<string, boolean>;
}

export interface ClipboardImageMeta {
  path: string;
  width: number;
  height: number;
  defaultOutputDir: string;
}

export interface ActiveSelection {
  sourceKind: "files" | "clipboard_image" | "none" | string;
  files: string[];
  clipboardImage: ClipboardImageMeta | null;
  recommendedMode: WheelMode | string;
}

export interface CursorMonitorInfo {
  cursorX: number;
  cursorY: number;
  windowX: number;
  windowY: number;
  dpiX: number;
  dpiY: number;
  scaleFactor: number;
  workLeft: number;
  workTop: number;
  workRight: number;
  workBottom: number;
}

export interface OverlayOpenedPayload {
  sessionId?: number;
  mode: WheelMode;
  trigger: "drag" | "shortcut" | "preview" | string;
  preview: boolean;
  sourceKind: "files" | "clipboard_image" | "none" | string;
  files: string[];
  clipboardImage: ClipboardImageMeta | null;
  cursorX: number;
  cursorY: number;
  x: number;
  y: number;
  scaleFactor: number;
}

export interface OverlayCursorMovePayload {
  x: number;
  y: number;
}

export interface OverlayCycleModePayload {
  seq: number;
}

export interface OverlayDragReleasePayload {
  sessionId: number;
  x: number;
  y: number;
}

export interface OverlayOleEnterPayload {
  paths: string[];
  x: number;
  y: number;
}

export interface OverlayOleDropPayload {
  sessionId: number;
  x: number;
  y: number;
  paths: string[];
}

export interface SelectionProbeResult {
  selection: ActiveSelection;
  monitor: CursorMonitorInfo;
  hooksPaused: boolean;
  activeShortcut: string;
}

export interface ToastPayload {
  success: boolean;
  pending?: boolean;
  kind?: "success" | "error" | "info";
  title: string;
  subtitle: string;
  durationMs: number;
  createdPaths: string[];
  primaryPath: string | null;
  canUndo: boolean;
  canReveal: boolean;
  undoId?: number | null;
}

export interface WheelHitResult {
  kind: "center" | "slice" | "suboption" | "outside";
  sliceIndex?: number;
  slice?: SliceDefinition;
  subOption?: SubOption;
}

export interface FilteredWheelContext {
  kind: FileContextKind;
  availableModes: WheelMode[];
  initialMode: WheelMode;
  slicesByMode: Record<WheelMode, SliceDefinition[]>;
}
