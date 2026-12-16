import { useEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import { motion, AnimatePresence } from "framer-motion";
import {
  AppWindow,
  Archive,
  Copy,
  FileImage,
  Files,
  FileText,
  FolderPlus,
  Image as ImageIcon,
  Maximize2,
  Minimize2,
  Monitor,
  Pencil,
  RotateCw,
  ScanText,
  Scissors,
  ShieldOff,
  Sparkles,
  type LucideIcon,
} from "lucide-react";
import type {
  SliceDefinition,
  SliceIconName,
  SubOption,
  WheelHitResult,
  WheelMode,
} from "../types/config";
import { getSlicesForMode, WHEEL_MODES } from "../data/slices";

export const ICON_MAP: Record<SliceIconName, LucideIcon> = {
  Image: ImageIcon,
  FileImage,
  Sparkles,
  AppWindow,
  FileText,
  Files,
  Scissors,
  Minimize2,
  Maximize2,
  RotateCw,
  ShieldOff,
  Archive,
  Copy,
  ClipboardImage: ImageIcon,
  ScanText,
  Pencil,
  FolderPlus,
  Monitor,
};

export const WHEEL_SIZE = 440;
export const WHEEL_CENTER = WHEEL_SIZE / 2;
export const INNER_R = 52;
export const OUTER_R = 148;
export const LABEL_R = 101;
export const SUB_INNER_R = 150;
export const SUB_OUTER_R = 200;
const SUB_LABEL_R = (SUB_INNER_R + SUB_OUTER_R) / 2;

function normalizeAngle(deg: number): number {
  return ((deg % 360) + 360) % 360;
}

function shortestAngleDelta(a: number, b: number): number {
  let d = normalizeAngle(a) - normalizeAngle(b);
  if (d > 180) d -= 360;
  if (d < -180) d += 360;
  return d;
}

function polarToCartesian(cx: number, cy: number, r: number, angleDeg: number) {
  const rad = ((angleDeg - 90) * Math.PI) / 180;
  return {
    x: cx + r * Math.cos(rad),
    y: cy + r * Math.sin(rad),
  };
}

function describeRingSlice(
  cx: number,
  cy: number,
  innerR: number,
  outerR: number,
  startAngle: number,
  endAngle: number
): string {
  const outerStart = polarToCartesian(cx, cy, outerR, startAngle);
  const outerEnd = polarToCartesian(cx, cy, outerR, endAngle);
  const innerEnd = polarToCartesian(cx, cy, innerR, endAngle);
  const innerStart = polarToCartesian(cx, cy, innerR, startAngle);
  const largeArc = endAngle - startAngle > 180 ? 1 : 0;

  return [
    `M ${outerStart.x.toFixed(2)} ${outerStart.y.toFixed(2)}`,
    `A ${outerR} ${outerR} 0 ${largeArc} 1 ${outerEnd.x.toFixed(2)} ${outerEnd.y.toFixed(2)}`,
    `L ${innerEnd.x.toFixed(2)} ${innerEnd.y.toFixed(2)}`,
    `A ${innerR} ${innerR} 0 ${largeArc} 0 ${innerStart.x.toFixed(2)} ${innerStart.y.toFixed(2)}`,
    "Z",
  ].join(" ");
}

function describeArcPath(
  cx: number,
  cy: number,
  r: number,
  startAngle: number,
  endAngle: number
): string {
  const start = polarToCartesian(cx, cy, r, startAngle);
  const end = polarToCartesian(cx, cy, r, endAngle);
  const largeArc = endAngle - startAngle > 180 ? 1 : 0;

  return `M ${start.x.toFixed(2)} ${start.y.toFixed(2)} A ${r} ${r} 0 ${largeArc} 1 ${end.x.toFixed(2)} ${end.y.toFixed(2)}`;
}

function getSliceGeometry(sliceCount: number, index: number) {
  const count = Math.max(sliceCount, 1);
  const stepDeg = 360 / count;
  const gapDeg = count === 1 ? 0 : 1.4;
  const startAngle = index * stepDeg + gapDeg / 2 - stepDeg / 2;
  const endAngle = (index + 1) * stepDeg - gapDeg / 2 - stepDeg / 2;
  const midAngle = (startAngle + endAngle) / 2;
  return { stepDeg, gapDeg, startAngle, endAngle, midAngle };
}

function getSubArcGeometry(midAngle: number, subCount: number, subIndex: number) {
  const stepDeg = Math.min(28, 120 / Math.max(subCount, 1));
  const gapDeg = 1.4;
  const totalSpan = subCount * stepDeg;
  const groupStart = midAngle - totalSpan / 2;
  const startAngle = groupStart + subIndex * stepDeg + gapDeg / 2;
  const endAngle = groupStart + (subIndex + 1) * stepDeg - gapDeg / 2;
  const subMid = (startAngle + endAngle) / 2;
  return { stepDeg, gapDeg, totalSpan, startAngle, endAngle, subMid };
}

export function hitTestWheel(
  x: number,
  y: number,
  slices: SliceDefinition[],
  expandedSliceIndex: number | null
): WheelHitResult {
  const dx = x - WHEEL_CENTER;
  const dy = y - WHEEL_CENTER;
  const r = Math.hypot(dx, dy);

  if (r < INNER_R) {
    return { kind: "center" };
  }

  const normAngle = normalizeAngle((Math.atan2(dy, dx) * 180) / Math.PI + 90);

  if (r >= INNER_R && r <= OUTER_R && slices.length > 0) {
    for (let i = 0; i < slices.length; i++) {
      const { stepDeg, gapDeg, midAngle } = getSliceGeometry(slices.length, i);
      if (
        slices.length === 1 ||
        Math.abs(shortestAngleDelta(normAngle, midAngle)) <= (stepDeg - gapDeg) / 2
      ) {
        return {
          kind: "slice",
          sliceIndex: i,
          slice: slices[i],
        };
      }
    }
  }

  if (
    expandedSliceIndex !== null &&
    expandedSliceIndex >= 0 &&
    expandedSliceIndex < slices.length &&
    r >= SUB_INNER_R &&
    r <= SUB_OUTER_R
  ) {
    const parent = slices[expandedSliceIndex];
    const subs = parent.subOptions;
    if (subs && subs.length > 0) {
      const { midAngle } = getSliceGeometry(slices.length, expandedSliceIndex);
      for (let j = 0; j < subs.length; j++) {
        const { stepDeg, gapDeg, subMid } = getSubArcGeometry(midAngle, subs.length, j);
        if (Math.abs(shortestAngleDelta(normAngle, subMid)) <= (stepDeg - gapDeg) / 2) {
          return {
            kind: "suboption",
            sliceIndex: expandedSliceIndex,
            slice: parent,
            subOption: subs[j],
          };
        }
      }
    }
  }

  return { kind: "outside" };
}

function isInExpandedCorridor(
  x: number,
  y: number,
  slices: SliceDefinition[],
  expandedSliceIndex: number | null
): boolean {
  if (expandedSliceIndex === null || expandedSliceIndex < 0 || expandedSliceIndex >= slices.length) {
    return false;
  }
  const parent = slices[expandedSliceIndex];
  if (!parent.subOptions || parent.subOptions.length === 0) return false;

  const dx = x - WHEEL_CENTER;
  const dy = y - WHEEL_CENTER;
  const r = Math.hypot(dx, dy);
  if (r < OUTER_R - 4 || r > SUB_OUTER_R) return false;

  const normAngle = normalizeAngle((Math.atan2(dy, dx) * 180) / Math.PI + 90);
  const { midAngle } = getSliceGeometry(slices.length, expandedSliceIndex);
  const { totalSpan } = getSubArcGeometry(midAngle, parent.subOptions.length, 0);
  return Math.abs(shortestAngleDelta(normAngle, midAngle)) <= totalSpan / 2 + 4;
}

interface RadialWheelProps {
  mode: WheelMode;
  enabledSlices: Record<string, boolean>;
  slicesOverride?: SliceDefinition[];
  availableModes?: WheelMode[];
  isDark?: boolean;
  externalPointer?: { x: number; y: number } | null;
  cancelOnCenterClick?: boolean;
  onExpandedSliceChange?: (index: number | null) => void;
  onCycleMode: () => void;
  onSelectSlice: (slice: SliceDefinition, subOption?: SubOption) => void;
  onCancel?: () => void;
}

export function RadialWheel({
  mode,
  enabledSlices,
  slicesOverride,
  availableModes,
  isDark = true,
  externalPointer = null,
  cancelOnCenterClick = false,
  onExpandedSliceChange,
  onCycleMode,
  onSelectSlice,
  onCancel,
}: RadialWheelProps) {
  const slices = useMemo(
    () => slicesOverride ?? getSlicesForMode(mode, enabledSlices),
    [slicesOverride, mode, enabledSlices]
  );
  const modesAvailable = useMemo(
    () =>
      availableModes && availableModes.length > 0
        ? availableModes
        : WHEEL_MODES.map((m) => m.id),
    [availableModes]
  );

  const containerRef = useRef<HTMLDivElement | null>(null);
  const [internalPointer, setInternalPointer] = useState<{ x: number; y: number } | null>(null);
  const [expandedSliceIndex, setExpandedSliceIndex] = useState<number | null>(null);
  const hoverTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const activePoint = externalPointer ?? internalPointer;

  const currentHit = useMemo(() => {
    if (!activePoint) return null;
    return hitTestWheel(activePoint.x, activePoint.y, slices, expandedSliceIndex);
  }, [activePoint, slices, expandedSliceIndex]);

  useEffect(() => {
    setExpandedSliceIndex(null);
    if (hoverTimerRef.current) {
      clearTimeout(hoverTimerRef.current);
      hoverTimerRef.current = null;
    }
  }, [mode, slices.length]);

  useEffect(() => {
    onExpandedSliceChange?.(expandedSliceIndex);
  }, [expandedSliceIndex, onExpandedSliceChange]);

  useEffect(() => {
    if (hoverTimerRef.current) {
      clearTimeout(hoverTimerRef.current);
      hoverTimerRef.current = null;
    }

    if (!activePoint) {
      setExpandedSliceIndex(null);
      return;
    }

    if (currentHit?.kind === "suboption") {
      return;
    }

    if (currentHit?.kind === "slice" && currentHit.sliceIndex !== undefined) {
      const idx = currentHit.sliceIndex;
      const slice = slices[idx];
      if (slice?.subOptions && slice.subOptions.length > 0) {
        if (expandedSliceIndex !== idx) {
          setExpandedSliceIndex(null);
          hoverTimerRef.current = setTimeout(() => {
            setExpandedSliceIndex(idx);
          }, 250);
        }
      } else {
        setExpandedSliceIndex(null);
      }
      return;
    }

    if (isInExpandedCorridor(activePoint.x, activePoint.y, slices, expandedSliceIndex)) {
      return;
    }

    setExpandedSliceIndex(null);
  }, [activePoint, currentHit, slices, expandedSliceIndex]);

  useEffect(() => {
    return () => {
      if (hoverTimerRef.current) clearTimeout(hoverTimerRef.current);
    };
  }, []);

  const handleMouseMove = (e: MouseEvent<HTMLDivElement>) => {
    if (externalPointer) return;
    const rect = containerRef.current?.getBoundingClientRect();
    if (!rect) return;
    const scaleX = WHEEL_SIZE / rect.width;
    const scaleY = WHEEL_SIZE / rect.height;
    setInternalPointer({
      x: (e.clientX - rect.left) * scaleX,
      y: (e.clientY - rect.top) * scaleY,
    });
  };

  const handleMouseLeave = () => {
    if (externalPointer) return;
    setInternalPointer(null);
    setExpandedSliceIndex(null);
  };

  const modeMeta = WHEEL_MODES.find((m) => m.id === mode) ?? WHEEL_MODES[0];
  const centerHovered = currentHit?.kind === "center";
  const hoveredSliceIdx =
    currentHit?.kind === "slice" || currentHit?.kind === "suboption"
      ? currentHit.sliceIndex ?? null
      : null;
  const hoveredSubId = currentHit?.kind === "suboption" ? currentHit.subOption?.id ?? null : null;

  const accent = isDark ? "#38bdf8" : "#0078d4";
  const surfaceFill = isDark ? "rgba(26, 26, 29, 0.95)" : "rgba(252, 252, 253, 0.97)";
  const subSurfaceFill = isDark ? "rgba(35, 35, 39, 0.96)" : "rgba(245, 246, 248, 0.98)";
  const subHoverFill = isDark ? "rgba(56, 189, 248, 0.16)" : "rgba(0, 120, 212, 0.10)";
  const hubFill = isDark ? "#151517" : "#ffffff";
  const hubHoverFill = isDark ? "#202024" : "#f3f4f6";
  const sliceHoverFill = isDark ? "rgba(56, 189, 248, 0.13)" : "rgba(0, 120, 212, 0.08)";
  const sliceIdleFill = "transparent";
  const dividerColor = isDark ? "rgba(255, 255, 255, 0.08)" : "rgba(0, 0, 0, 0.08)";
  const borderHover = isDark ? "rgba(56, 189, 248, 0.38)" : "rgba(0, 120, 212, 0.32)";
  const iconIdle = isDark ? "#a1a1aa" : "#52525b";
  const iconActive = isDark ? "#ffffff" : "#09090b";

  const expandedSlice =
    expandedSliceIndex !== null && expandedSliceIndex >= 0 && expandedSliceIndex < slices.length
      ? slices[expandedSliceIndex]
      : null;

  return (
    <motion.div
      ref={containerRef}
      initial={{ scale: 0.96, opacity: 0 }}
      animate={{ scale: 1, opacity: 1 }}
      transition={{ duration: 0.12, ease: [0.23, 1, 0.32, 1] }}
      onMouseMove={handleMouseMove}
      onMouseLeave={handleMouseLeave}
      className="relative flex h-[440px] w-[440px] items-center justify-center select-none"
    >
      <svg
        width={WHEEL_SIZE}
        height={WHEEL_SIZE}
        viewBox={`0 0 ${WHEEL_SIZE} ${WHEEL_SIZE}`}
        className="overflow-visible"
        style={{
          filter: isDark
            ? "drop-shadow(0 8px 20px rgba(0, 0, 0, 0.42))"
            : "drop-shadow(0 6px 16px rgba(0, 0, 0, 0.12))",
        }}
      >
        <defs>
          <linearGradient id="ewSpecularRim" x1="0%" y1="0%" x2="0%" y2="100%">
            <stop
              offset="0%"
              stopColor={isDark ? "rgba(255,255,255,0.22)" : "rgba(255,255,255,0.95)"}
            />
            <stop
              offset="45%"
              stopColor={isDark ? "rgba(255,255,255,0.06)" : "rgba(0,0,0,0.06)"}
            />
            <stop
              offset="100%"
              stopColor={isDark ? "rgba(255,255,255,0.08)" : "rgba(0,0,0,0.12)"}
            />
          </linearGradient>
        </defs>

        {/* Nearly-invisible hit-testable backdrop so WebView2 IDropTarget accepts OLE drops */}
        <circle
          cx={WHEEL_CENTER}
          cy={WHEEL_CENTER}
          r={SUB_OUTER_R + 4}
          fill="rgba(0, 0, 0, 0.004)"
        />

        {/* Base WinUI 3 matte disc with subtle 1px top-edge specular rim */}
        <circle
          cx={WHEEL_CENTER}
          cy={WHEEL_CENTER}
          r={OUTER_R}
          fill={surfaceFill}
          stroke="url(#ewSpecularRim)"
          strokeWidth={1}
        />

        {/* Machined hairline inner ring separating slices and hub */}
        <circle
          cx={WHEEL_CENTER}
          cy={WHEEL_CENTER}
          r={INNER_R}
          fill="none"
          stroke={dividerColor}
          strokeWidth={0.75}
        />

        {/* Primary radial slices (fade cleanly on mode switch without bouncing the outer ring) */}
        <AnimatePresence mode="wait">
          <motion.g
            key={mode}
            initial={{ opacity: 0.4 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0.4 }}
            transition={{ duration: 0.085, ease: [0.23, 1, 0.32, 1] }}
          >
            {slices.length === 0 ? (
              <circle
                cx={WHEEL_CENTER}
                cy={WHEEL_CENTER}
                r={(INNER_R + OUTER_R) / 2}
                fill="none"
                stroke={dividerColor}
                strokeDasharray="3 3"
              />
            ) : (
              slices.map((slice, index) => {
                const { startAngle, endAngle, midAngle } = getSliceGeometry(slices.length, index);
                const isHovered = hoveredSliceIdx === index;
                const isExpanded = expandedSliceIndex === index;
                const pathD =
                  slices.length === 1
                    ? describeRingSlice(WHEEL_CENTER, WHEEL_CENTER, INNER_R, OUTER_R, 0, 359.9)
                    : describeRingSlice(
                        WHEEL_CENTER,
                        WHEEL_CENTER,
                        INNER_R,
                        OUTER_R,
                        startAngle,
                        endAngle
                      );

                const accentArcD =
                  slices.length === 1
                    ? describeArcPath(WHEEL_CENTER, WHEEL_CENTER, OUTER_R - 1, 0, 359.9)
                    : describeArcPath(
                        WHEEL_CENTER,
                        WHEEL_CENTER,
                        OUTER_R - 1,
                        startAngle + 2,
                        endAngle - 2
                      );

                const labelPos = polarToCartesian(
                  WHEEL_CENTER,
                  WHEEL_CENTER,
                  slices.length === 1 ? (INNER_R + OUTER_R) / 2 : LABEL_R,
                  slices.length === 1 ? 0 : midAngle
                );
                const dotLeftPos = polarToCartesian(
                  WHEEL_CENTER,
                  WHEEL_CENTER,
                  OUTER_R - 8,
                  slices.length === 1 ? -2.2 : midAngle - 2.2
                );
                const dotRightPos = polarToCartesian(
                  WHEEL_CENTER,
                  WHEEL_CENTER,
                  OUTER_R - 8,
                  slices.length === 1 ? 2.2 : midAngle + 2.2
                );
                const Icon = ICON_MAP[slice.icon];

                return (
                  <g
                    key={slice.id}
                    className="cursor-pointer"
                    onDragOver={(e) => e.preventDefault()}
                    onDrop={(e) => {
                      e.preventDefault();
                      onSelectSlice(slice);
                    }}
                    onClick={() => onSelectSlice(slice)}
                  >
                    <path
                      d={pathD}
                      fill={isHovered ? sliceHoverFill : sliceIdleFill}
                      stroke={isHovered ? borderHover : dividerColor}
                      strokeWidth={isHovered ? 1 : 0.75}
                      style={{
                        transition: "fill 100ms ease-out, stroke 100ms ease-out",
                      }}
                    />

                    {isHovered && (
                      <path
                        d={accentArcD}
                        fill="none"
                        stroke={accent}
                        strokeWidth={2.2}
                        strokeLinecap="round"
                        className="pointer-events-none"
                      />
                    )}

                    {slice.subOptions && slice.subOptions.length > 0 && (
                      <g className="pointer-events-none">
                        <circle
                          cx={dotLeftPos.x}
                          cy={dotLeftPos.y}
                          r={1.35}
                          fill={isHovered || isExpanded ? accent : iconIdle}
                        />
                        <circle
                          cx={dotRightPos.x}
                          cy={dotRightPos.y}
                          r={1.35}
                          fill={isHovered || isExpanded ? accent : iconIdle}
                        />
                      </g>
                    )}

                    <g transform={`translate(${labelPos.x}, ${labelPos.y})`}>
                      <foreignObject
                        x={-34}
                        y={-21}
                        width={68}
                        height={42}
                        className="pointer-events-none"
                      >
                        <div className="flex h-full w-full flex-col items-center justify-center gap-1 text-center">
                          <Icon
                            size={16}
                            strokeWidth={1.75}
                            style={{
                              color: isHovered ? iconActive : iconIdle,
                              transition: "color 100ms ease-out",
                            }}
                          />
                          <span
                            className={`text-[11px] font-medium leading-none tracking-tight ${
                              isHovered
                                ? isDark
                                  ? "text-white"
                                  : "text-zinc-950"
                                : isDark
                                ? "text-zinc-200"
                                : "text-zinc-800"
                            }`}
                          >
                            {slice.shortLabel}
                          </span>
                        </div>
                      </foreignObject>
                    </g>
                  </g>
                );
              })
            )}
          </motion.g>
        </AnimatePresence>

        {/* Flush outer radial sub-menu arcs on 250ms hover */}
        <AnimatePresence>
          {expandedSlice &&
            expandedSliceIndex !== null &&
            expandedSlice.subOptions &&
            expandedSlice.subOptions.length > 0 && (
              <motion.g
                key={`sub-${expandedSlice.id}`}
                initial={{ opacity: 0, scale: 0.985 }}
                animate={{ opacity: 1, scale: 1 }}
                exit={{ opacity: 0, scale: 0.985 }}
                transition={{ duration: 0.1, ease: [0.23, 1, 0.32, 1] }}
                style={{ transformOrigin: `${WHEEL_CENTER}px ${WHEEL_CENTER}px` }}
              >
                {expandedSlice.subOptions.map((sub, subIdx) => {
                  const { midAngle } = getSliceGeometry(slices.length, expandedSliceIndex);
                  const { startAngle, endAngle, subMid } = getSubArcGeometry(
                    midAngle,
                    expandedSlice.subOptions!.length,
                    subIdx
                  );
                  const subPath = describeRingSlice(
                    WHEEL_CENTER,
                    WHEEL_CENTER,
                    SUB_INNER_R,
                    SUB_OUTER_R,
                    startAngle,
                    endAngle
                  );
                  const subAccentArc = describeArcPath(
                    WHEEL_CENTER,
                    WHEEL_CENTER,
                    SUB_OUTER_R - 1,
                    startAngle + 1.5,
                    endAngle - 1.5
                  );
                  const subPos = polarToCartesian(
                    WHEEL_CENTER,
                    WHEEL_CENTER,
                    SUB_LABEL_R,
                    subMid
                  );
                  const isSubHovered = hoveredSubId === sub.id;

                  return (
                    <g
                      key={sub.id}
                      className="cursor-pointer"
                      onDragOver={(e) => e.preventDefault()}
                      onDrop={(e) => {
                        e.preventDefault();
                        e.stopPropagation();
                        onSelectSlice(expandedSlice, sub);
                      }}
                      onClick={(e) => {
                        e.stopPropagation();
                        onSelectSlice(expandedSlice, sub);
                      }}
                    >
                      <path
                        d={subPath}
                        fill={isSubHovered ? subHoverFill : subSurfaceFill}
                        stroke={isSubHovered ? borderHover : dividerColor}
                        strokeWidth={isSubHovered ? 1 : 0.75}
                        style={{
                          transition: "fill 100ms ease-out, stroke 100ms ease-out",
                        }}
                      />
                      {isSubHovered && (
                        <path
                          d={subAccentArc}
                          fill="none"
                          stroke={accent}
                          strokeWidth={2.2}
                          strokeLinecap="round"
                          className="pointer-events-none"
                        />
                      )}
                      <foreignObject
                        x={subPos.x - 28}
                        y={subPos.y - 10}
                        width={56}
                        height={20}
                        className="pointer-events-none"
                      >
                        <div className="flex h-full w-full items-center justify-center text-center">
                          <span
                            className={`text-[10.5px] font-medium leading-none tracking-tight tabular-nums ${
                              isSubHovered
                                ? isDark
                                  ? "text-white"
                                  : "text-zinc-950"
                                : isDark
                                ? "text-zinc-200"
                                : "text-zinc-800"
                            }`}
                          >
                            {sub.shortLabel ?? sub.label}
                          </span>
                        </div>
                      </foreignObject>
                    </g>
                  );
                })}
              </motion.g>
            )}
        </AnimatePresence>

        {/* Crisp solid-feeling Center Hub: mode name + indicator dots + tiny Shift keycap */}
        <g
          className="cursor-pointer"
          onClick={() => {
            if (cancelOnCenterClick && onCancel) {
              onCancel();
            } else {
              onCycleMode();
            }
          }}
        >
          <circle
            cx={WHEEL_CENTER}
            cy={WHEEL_CENTER}
            r={INNER_R - 4}
            fill={centerHovered ? hubHoverFill : hubFill}
            stroke="url(#ewSpecularRim)"
            strokeWidth={1}
            style={{ transition: "fill 100ms ease-out" }}
          />
          <foreignObject
            x={WHEEL_CENTER - 40}
            y={WHEEL_CENTER - 26}
            width={80}
            height={52}
            className="pointer-events-none"
          >
            <div className="flex h-full w-full flex-col items-center justify-center gap-1 text-center">
              <span
                className={`text-[12px] font-semibold leading-none tracking-tight ${
                  isDark ? "text-zinc-100" : "text-zinc-900"
                }`}
              >
                {cancelOnCenterClick && centerHovered ? "Cancel" : modeMeta.label}
              </span>
              {!(cancelOnCenterClick && centerHovered) && modesAvailable.length > 1 && (
                <>
                  <div className="flex items-center gap-1 py-[1px]">
                    {modesAvailable.map((m) => (
                      <span
                        key={m}
                        className="h-[3.5px] w-[3.5px] rounded-full transition-colors duration-100"
                        style={{
                          backgroundColor:
                            m === mode
                              ? accent
                              : isDark
                              ? "rgba(255,255,255,0.2)"
                              : "rgba(0,0,0,0.2)",
                        }}
                      />
                    ))}
                  </div>
                  <kbd
                    className={`rounded-[3px] border px-1.5 py-[1px] font-sans text-[9px] font-medium leading-none ${
                      isDark
                        ? "border-white/12 bg-white/5 text-zinc-400"
                        : "border-black/12 bg-black/4 text-zinc-500"
                    }`}
                  >
                    Shift
                  </kbd>
                </>
              )}
            </div>
          </foreignObject>
        </g>
      </svg>
    </motion.div>
  );
}
