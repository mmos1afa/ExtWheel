import { useEffect } from "react";
import { OverlayView } from "./components/OverlayView";
import { RenamePromptView } from "./components/RenamePromptView";
import { SettingsView } from "./components/SettingsView";
import { ToastView } from "./components/ToastView";
import { useTheme } from "./hooks/useTheme";
import { useAppStore } from "./stores/useAppStore";

function resolveWindowView(): "overlay" | "toast" | "rename" | "settings" {
  if (typeof window === "undefined") return "settings";
  const hash = window.location.hash.replace("#", "").toLowerCase();
  if (hash === "overlay") return "overlay";
  if (hash === "toast") return "toast";
  if (hash === "rename") return "rename";
  return "settings";
}

export default function App() {
  const view = resolveWindowView();
  const { config, load } = useAppStore();
  const resolvedTheme = useTheme(config.theme);

  useEffect(() => {
    let cancelled = false;
    let cleanup: (() => void) | undefined;
    void load().then((fn) => {
      if (cancelled) {
        fn();
      } else {
        cleanup = fn;
      }
    });
    return () => {
      cancelled = true;
      if (cleanup) cleanup();
    };
  }, [load]);

  if (view === "overlay") {
    return <OverlayView resolvedTheme={resolvedTheme} />;
  }

  if (view === "toast") {
    return <ToastView resolvedTheme={resolvedTheme} />;
  }

  if (view === "rename") {
    return <RenamePromptView resolvedTheme={resolvedTheme} />;
  }

  return <SettingsView resolvedTheme={resolvedTheme} />;
}
