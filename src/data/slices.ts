import type {
  FileContextKind,
  FilteredWheelContext,
  SliceDefinition,
  WheelMode,
} from "../types/config";

export const WHEEL_MODES: { id: WheelMode; label: string }[] = [
  { id: "convert", label: "Convert" },
  { id: "tools", label: "Tools" },
  { id: "actions", label: "Actions" },
];

export const SLICE_CATALOG: SliceDefinition[] = [
  // Mode 1: Convert
  {
    id: "convert.png",
    mode: "convert",
    label: "Convert to PNG",
    shortLabel: "PNG",
    description: "Lossless image conversion with alpha transparency.",
    icon: "Image",
  },
  {
    id: "convert.jpg",
    mode: "convert",
    label: "Convert to JPG",
    shortLabel: "JPG",
    description: "Compact JPEG export ideal for photos and sharing.",
    icon: "FileImage",
  },
  {
    id: "convert.webp",
    mode: "convert",
    label: "Convert to WebP",
    shortLabel: "WebP",
    description: "Modern high-efficiency web image format.",
    icon: "Sparkles",
  },
  {
    id: "convert.ico",
    mode: "convert",
    label: "Convert to ICO",
    shortLabel: "ICO",
    description: "Multi-size Windows application icon export.",
    icon: "AppWindow",
  },
  {
    id: "convert.pdf",
    mode: "convert",
    label: "Convert to PDF",
    shortLabel: "PDF",
    description: "Export images or Word documents into a PDF.",
    icon: "FileText",
  },
  {
    id: "convert.txt",
    mode: "convert",
    label: "Convert to TXT",
    shortLabel: "TXT",
    description: "Extract plain text from a Word document.",
    icon: "FileText",
  },
  {
    id: "convert.merge_pdf",
    mode: "convert",
    label: "Merge PDFs",
    shortLabel: "Merge PDF",
    description: "Combine multiple selected PDF files into one.",
    icon: "Files",
  },
  {
    id: "convert.extract_pages",
    mode: "convert",
    label: "Extract Pages",
    shortLabel: "Extract",
    description: "Split or extract individual pages from a PDF.",
    icon: "Scissors",
  },

  // Mode 2: Tools
  {
    id: "tools.compress",
    mode: "tools",
    label: "Compress",
    shortLabel: "Compress",
    description: "Batch image compression targeting size or quality.",
    icon: "Minimize2",
    subOptions: [
      { id: "under_1mb", label: "Under 1 MB", shortLabel: "<1 MB" },
      { id: "under_500kb", label: "Under 500 KB", shortLabel: "<500 KB" },
      { id: "balanced_80", label: "Balanced 80%", shortLabel: "80%" },
    ],
  },
  {
    id: "tools.resize",
    mode: "tools",
    label: "Resize",
    shortLabel: "Resize",
    description: "Scale images cleanly with aspect-preserving presets.",
    icon: "Maximize2",
    subOptions: [
      { id: "50_percent", label: "50%", shortLabel: "50%" },
      { id: "1080p", label: "1080p", shortLabel: "1080p" },
      { id: "720p", label: "720p", shortLabel: "720p" },
      { id: "square_1024", label: "Square 1024px", shortLabel: "1024px" },
    ],
  },
  {
    id: "tools.rotate",
    mode: "tools",
    label: "Rotate",
    shortLabel: "Rotate",
    description: "Lossless orientation adjustments and horizontal flip.",
    icon: "RotateCw",
    subOptions: [
      { id: "cw_90", label: "90° CW", shortLabel: "90° CW" },
      { id: "ccw_90", label: "90° CCW", shortLabel: "90° CCW" },
      { id: "flip_h", label: "Flip H", shortLabel: "Flip H" },
    ],
  },
  {
    id: "tools.strip_metadata",
    mode: "tools",
    label: "Strip Metadata",
    shortLabel: "Strip EXIF",
    description: "Remove EXIF, GPS, and camera tags before sharing.",
    icon: "ShieldOff",
  },

  // Mode 3: Actions
  {
    id: "actions.zip",
    mode: "actions",
    label: "Zip Archive",
    shortLabel: "Zip",
    description: "Bundle selected files or folders into a .zip archive.",
    icon: "Archive",
  },
  {
    id: "actions.copy_path",
    mode: "actions",
    label: "Copy Path",
    shortLabel: "Copy Path",
    description: "Copy the full Windows path to the clipboard.",
    icon: "Copy",
  },
  {
    id: "actions.copy_image",
    mode: "actions",
    label: "Copy Image",
    shortLabel: "Copy Img",
    description: "Copy decoded image pixels directly to the clipboard.",
    icon: "ClipboardImage",
  },
  {
    id: "actions.copy_text",
    mode: "actions",
    label: "Copy Text (OCR)",
    shortLabel: "Copy Text",
    description: "Extract text offline using Windows OCR and copy to clipboard.",
    icon: "ScanText",
  },
  {
    id: "actions.batch_rename",
    mode: "actions",
    label: "Rename",
    shortLabel: "Rename",
    description: "Rename file(s) or folders with a custom name or preset.",
    icon: "Pencil",
  },
  {
    id: "actions.group_folder",
    mode: "actions",
    label: "Group into New Folder",
    shortLabel: "New Folder",
    description: "Create a new folder and move selected items into it.",
    icon: "FolderPlus",
  },
  {
    id: "actions.set_wallpaper",
    mode: "actions",
    label: "Set as Wallpaper",
    shortLabel: "Wallpaper",
    description: "Apply an image directly as your Windows desktop wallpaper.",
    icon: "Monitor",
  },
];

export const DEFAULT_ENABLED_SLICES: Record<string, boolean> = Object.fromEntries(
  SLICE_CATALOG.map((slice) => [slice.id, true])
);

const IMAGE_EXTS = new Set(["png", "jpg", "jpeg", "webp", "bmp", "ico", "tiff", "tif"]);
const WORD_EXTS = new Set(["docx", "doc", "rtf"]);
const PDF_EXTS = new Set(["pdf"]);

function getFileExtension(path: string): string {
  if (path.endsWith("/") || path.endsWith("\\")) return "";
  const base = path.split(/[\\/]/).pop() ?? "";
  const dot = base.lastIndexOf(".");
  if (dot <= 0) return "";
  return base.slice(dot + 1).toLowerCase();
}

function normalizeImageFormat(ext: string): string {
  if (ext === "jpeg") return "jpg";
  if (ext === "tif") return "tiff";
  return ext;
}

function classifyFiles(files: string[]): FileContextKind {
  if (files.length === 0) return "none";

  let allImages = true;
  let allWord = true;
  let allPdf = true;

  for (const f of files) {
    const ext = getFileExtension(f);
    if (!IMAGE_EXTS.has(ext)) allImages = false;
    if (!WORD_EXTS.has(ext)) allWord = false;
    if (!PDF_EXTS.has(ext)) allPdf = false;
  }

  if (allImages) return "images";
  if (allWord) return "word";
  if (allPdf) return "pdf";
  return "other";
}

function byIds(ids: string[], enabledSlices: Record<string, boolean>): SliceDefinition[] {
  const idSet = new Set(ids);
  return SLICE_CATALOG.filter(
    (slice) => idSet.has(slice.id) && enabledSlices[slice.id] !== false
  );
}

export function getSlicesForMode(
  mode: WheelMode,
  enabledSlices: Record<string, boolean>
): SliceDefinition[] {
  return SLICE_CATALOG.filter(
    (slice) => slice.mode === mode && enabledSlices[slice.id] !== false
  );
}

export function getFilteredWheelContext(
  files: string[],
  enabledSlices: Record<string, boolean>
): FilteredWheelContext {
  const kind = classifyFiles(files);

  if (kind === "none") {
    const slicesByMode: Record<WheelMode, SliceDefinition[]> = {
      convert: getSlicesForMode("convert", enabledSlices),
      tools: getSlicesForMode("tools", enabledSlices),
      actions: getSlicesForMode("actions", enabledSlices),
    };
    return {
      kind,
      availableModes: ["convert", "tools", "actions"],
      initialMode: "convert",
      slicesByMode,
    };
  }

  const isSingle = files.length === 1;
  const isMulti = files.length >= 2;
  const multiOnlyActions = isMulti ? ["actions.group_folder"] : [];

  if (kind === "images") {
    const normalizedExts = new Set(files.map((f) => normalizeImageFormat(getFileExtension(f))));
    const uniformExt = normalizedExts.size === 1 ? Array.from(normalizedExts)[0] : null;

    const convertIds = ["convert.png", "convert.jpg", "convert.webp", "convert.ico", "convert.pdf"].filter(
      (id) => !uniformExt || id !== `convert.${uniformExt}`
    );

    const actionIds = [
      "actions.zip",
      ...(isSingle ? ["actions.copy_path"] : []),
      "actions.copy_image",
      ...(isSingle ? ["actions.copy_text"] : []),
      "actions.batch_rename",
      ...multiOnlyActions,
      "actions.set_wallpaper",
    ];

    const slicesByMode: Record<WheelMode, SliceDefinition[]> = {
      convert: byIds(convertIds, enabledSlices),
      tools: byIds(
        ["tools.compress", "tools.resize", "tools.rotate", "tools.strip_metadata"],
        enabledSlices
      ),
      actions: byIds(actionIds, enabledSlices),
    };

    const availableModes = (["convert", "tools", "actions"] as WheelMode[]).filter(
      (m) => slicesByMode[m].length > 0
    );
    const safeModes = availableModes.length > 0 ? availableModes : (["actions"] as WheelMode[]);

    return {
      kind,
      availableModes: safeModes,
      initialMode: safeModes[0],
      slicesByMode,
    };
  }

  if (kind === "word") {
    const actionIds = [
      "actions.zip",
      ...(isSingle ? ["actions.copy_path"] : []),
      "actions.batch_rename",
      ...multiOnlyActions,
    ];
    const slicesByMode: Record<WheelMode, SliceDefinition[]> = {
      convert: byIds(["convert.pdf", "convert.txt"], enabledSlices),
      tools: [],
      actions: byIds(actionIds, enabledSlices),
    };
    const availableModes = (["convert", "actions"] as WheelMode[]).filter(
      (m) => slicesByMode[m].length > 0
    );
    const safeModes = availableModes.length > 0 ? availableModes : (["actions"] as WheelMode[]);

    return {
      kind,
      availableModes: safeModes,
      initialMode: safeModes[0],
      slicesByMode,
    };
  }

  if (kind === "pdf") {
    const convertIds = isMulti
      ? ["convert.merge_pdf", "convert.extract_pages"]
      : ["convert.extract_pages"];
    const actionIds = [
      "actions.zip",
      ...(isSingle ? ["actions.copy_path"] : []),
      "actions.batch_rename",
      ...multiOnlyActions,
    ];
    const slicesByMode: Record<WheelMode, SliceDefinition[]> = {
      convert: byIds(convertIds, enabledSlices),
      tools: [],
      actions: byIds(actionIds, enabledSlices),
    };
    const availableModes = (["convert", "actions"] as WheelMode[]).filter(
      (m) => slicesByMode[m].length > 0
    );
    const safeModes = availableModes.length > 0 ? availableModes : (["actions"] as WheelMode[]);

    return {
      kind,
      availableModes: safeModes,
      initialMode: safeModes[0],
      slicesByMode,
    };
  }

  // Other files, folders, or mixed selections open directly into Actions mode
  const actionIds = [
    "actions.zip",
    ...(isSingle ? ["actions.copy_path"] : []),
    "actions.batch_rename",
    ...multiOnlyActions,
  ];
  const slicesByMode: Record<WheelMode, SliceDefinition[]> = {
    convert: [],
    tools: [],
    actions: byIds(actionIds, enabledSlices),
  };

  return {
    kind: "other",
    availableModes: ["actions"],
    initialMode: "actions",
    slicesByMode,
  };
}
