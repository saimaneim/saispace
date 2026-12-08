import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Copy, Minus, Square, X } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { t } from "../lib/i18n";

export function WindowControls() {
  // Window chrome only exists inside Tauri; in a plain browser the whole app
  // still renders, so the header must not read Tauri internals during render.
  if (!isTauri()) return null;
  return <TauriWindowControls />;
}

function TauriWindowControls() {
  const [isMaximized, setIsMaximized] = useState(false);
  const appWindow = useMemo(() => getCurrentWindow(), []);

  useEffect(() => {
    let mounted = true;

    const syncMaximizedState = async () => {
      try {
        const maximized = await appWindow.isMaximized();
        if (mounted) {
          setIsMaximized(maximized);
        }
      } catch {
        return;
      }
    };

    syncMaximizedState();

    const unlistenResize = appWindow.onResized?.(() => {
      syncMaximizedState();
    });

    return () => {
      mounted = false;
      unlistenResize?.then((dispose) => dispose());
    };
  }, [appWindow]);

  // The window is transparent so the app rounds its own corners; a maximized
  // window is flush with the screen edges and must stay square.
  useEffect(() => {
    document.documentElement.classList.toggle("is-maximized", isMaximized);
  }, [isMaximized]);

  const handleMinimize = async () => {
    try {
      await appWindow.minimize();
    } catch {
      return;
    }
  };

  const handleToggleMaximize = async () => {
    try {
      await appWindow.toggleMaximize();
      const maximized = await appWindow.isMaximized();
      setIsMaximized(maximized);
    } catch {
      return;
    }
  };

  const handleClose = async () => {
    try {
      await appWindow.close();
    } catch {
      return;
    }
  };

  const base =
    "h-full w-11 flex items-center justify-center text-fog transition-colors duration-[120ms] focus:outline-none";

  return (
    <div className="pointer-events-auto flex h-full flex-shrink-0 items-center">
      <button
        type="button"
        onClick={handleMinimize}
        aria-label={t("Minimize window")}
        className={`${base} hover:text-paper hover:bg-elevated`}
      >
        <Minus className="h-4 w-4" />
      </button>
      <button
        type="button"
        onClick={handleToggleMaximize}
        aria-label={isMaximized ? t("Restore window") : t("Maximize window")}
        className={`${base} hover:text-paper hover:bg-elevated`}
      >
        {isMaximized ? (
          <Copy className="h-3.5 w-3.5 rotate-180" />
        ) : (
          <Square className="h-3.5 w-3.5" />
        )}
      </button>
      <button
        type="button"
        onClick={handleClose}
        aria-label={t("Close window")}
        className={`${base} hover:text-paper hover:bg-coral-red`}
      >
        <X className="h-4 w-4" />
      </button>
    </div>
  );
}
