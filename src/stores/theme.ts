import { create } from "zustand";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { tauri } from "../api/tauri";
import {
  applyTheme,
  mediaQueryScheme,
  normalizeMode,
  normalizePalette,
  readMirrorTheme,
  resolveScheme,
  THEME_MODE_KEY,
  THEME_PALETTE_KEY,
  writeMirror,
  type ThemeMode,
  type ThemePaletteId,
  type ThemeScheme,
} from "../lib/theme";

interface ThemeStore {
  mode: ThemeMode;
  palette: ThemePaletteId;
  /** 系统当前明暗（来自 Tauri 窗口主题 / matchMedia） */
  systemScheme: ThemeScheme;
  /** 实际生效的明暗 */
  scheme: ThemeScheme;
  setMode: (mode: ThemeMode) => void;
  setPalette: (palette: ThemePaletteId) => void;
  /** 读取持久化设置并监听系统主题切换；返回清理函数 */
  init: () => () => void;
}

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function persistSetting(key: string, value: string): void {
  void tauri.settingsSet(key, value).catch(() => {
    // 设置写入失败不影响当前会话的主题切换（localStorage 镜像仍生效）
  });
}

const initialMirror = typeof window !== "undefined" ? readMirrorTheme() : { palette: "netease" as const, mode: "system" as const };
const initialSystem = typeof window !== "undefined" ? mediaQueryScheme() : "light";

export const useThemeStore = create<ThemeStore>((set, get) => {
  const sync = (palette: ThemePaletteId, mode: ThemeMode, systemScheme: ThemeScheme) => {
    const scheme = resolveScheme(mode, systemScheme);
    applyTheme(palette, scheme);
    set({ palette, mode, systemScheme, scheme });
  };

  return {
    mode: initialMirror.mode,
    palette: initialMirror.palette,
    systemScheme: initialSystem,
    scheme: resolveScheme(initialMirror.mode, initialSystem),

    setMode: (mode) => {
      writeMirror(get().palette, mode);
      persistSetting(THEME_MODE_KEY, mode);
      sync(get().palette, mode, get().systemScheme);
    },

    setPalette: (palette) => {
      writeMirror(palette, get().mode);
      persistSetting(THEME_PALETTE_KEY, palette);
      sync(palette, get().mode, get().systemScheme);
    },

    init: () => {
      let disposed = false;
      const cleanups: Array<() => void> = [];

      // 1) 读取 SQLite 中的持久化设置（缺失时保留镜像值）
      void tauri
        .settingsGetAll()
        .then((settings) => {
          if (disposed) return;
          const palette = settings[THEME_PALETTE_KEY] !== undefined
            ? normalizePalette(settings[THEME_PALETTE_KEY])
            : get().palette;
          const mode = settings[THEME_MODE_KEY] !== undefined
            ? normalizeMode(settings[THEME_MODE_KEY])
            : get().mode;
          writeMirror(palette, mode);
          sync(palette, mode, get().systemScheme);
        })
        .catch(() => {
          // 读取失败（例如浏览器预览）时沿用默认值
        });

      // 2) 监听系统明暗切换：
      //    - Tauri 窗口主题（Linux 下由 tao 通过 XDG Portal color-scheme 监听，并同步 GTK 的 prefer-dark）
      //    - matchMedia 作为浏览器 / 无 Portal 环境的兜底
      const updateSystem = (next: ThemeScheme) => {
        if (disposed || get().systemScheme === next) return;
        sync(get().palette, get().mode, next);
      };

      if (typeof window !== "undefined" && typeof window.matchMedia === "function") {
        const query = window.matchMedia("(prefers-color-scheme: dark)");
        const onMediaChange = () => updateSystem(query.matches ? "dark" : "light");
        if (typeof query.addEventListener === "function") {
          query.addEventListener("change", onMediaChange);
          cleanups.push(() => query.removeEventListener("change", onMediaChange));
        } else {
          // 旧版 WebKit 兼容
          query.addListener(onMediaChange);
          cleanups.push(() => query.removeListener(onMediaChange));
        }
      }

      if (isTauriRuntime()) {
        try {
          const win = getCurrentWindow();
          void win
            .theme()
            .then((theme) => {
              if (theme === "dark" || theme === "light") updateSystem(theme);
            })
            .catch(() => {});
          void win
            .onThemeChanged(({ payload }) => {
              if (payload === "dark" || payload === "light") updateSystem(payload);
            })
            .then((unlisten) => {
              if (disposed) unlisten();
              else cleanups.push(unlisten);
            })
            .catch(() => {});
        } catch {
          // 忽略：matchMedia 兜底
        }
      }

      // 立即按当前状态套用一次
      sync(get().palette, get().mode, get().systemScheme);

      return () => {
        disposed = true;
        cleanups.forEach((fn) => fn());
      };
    },
  };
});
