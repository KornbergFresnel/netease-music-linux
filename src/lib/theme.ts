/** 外观主题：明暗模式（跟随系统 / 浅色 / 深色）与内置配色方案。 */

export type ThemeMode = "system" | "light" | "dark";
export type ThemeScheme = "light" | "dark";
export type ThemePaletteId =
  | "netease"
  | "github"
  | "onedark"
  | "dracula"
  | "nord"
  | "solarized";

export interface ThemeSwatch {
  bg: string;
  surface: string;
  accent: string;
}

export interface ThemePalette {
  id: ThemePaletteId;
  name: string;
  hint: string;
  light: ThemeSwatch;
  dark: ThemeSwatch;
}

export const THEME_MODE_KEY = "theme_mode";
export const THEME_PALETTE_KEY = "theme_palette";

const MIRROR_MODE_KEY = "netease-linux.theme.mode";
const MIRROR_PALETTE_KEY = "netease-linux.theme.palette";

export const THEME_PALETTES: ThemePalette[] = [
  {
    id: "netease",
    name: "网易云红",
    hint: "默认",
    light: { bg: "#f5f6f8", surface: "#ffffff", accent: "#ec4141" },
    dark: { bg: "#16171b", surface: "#1e2026", accent: "#ec4141" },
  },
  {
    id: "github",
    name: "GitHub",
    hint: "Primer",
    light: { bg: "#f6f8fa", surface: "#ffffff", accent: "#0969da" },
    dark: { bg: "#0d1117", surface: "#161b22", accent: "#1f6feb" },
  },
  {
    id: "onedark",
    name: "One Dark",
    hint: "Atom",
    light: { bg: "#fafafa", surface: "#ffffff", accent: "#4078f2" },
    dark: { bg: "#282c34", surface: "#21252b", accent: "#3d73d9" },
  },
  {
    id: "dracula",
    name: "Dracula",
    hint: "吸血鬼",
    light: { bg: "#f4f1ea", surface: "#fffdf8", accent: "#7c3aed" },
    dark: { bg: "#282a36", surface: "#21222c", accent: "#7c5cff" },
  },
  {
    id: "nord",
    name: "Nord",
    hint: "北欧极地",
    light: { bg: "#eceff4", surface: "#ffffff", accent: "#5e81ac" },
    dark: { bg: "#2e3440", surface: "#3b4252", accent: "#5e81ac" },
  },
  {
    id: "solarized",
    name: "Solarized",
    hint: "经典护眼",
    light: { bg: "#fdf6e3", surface: "#fffbf0", accent: "#cb4b16" },
    dark: { bg: "#002b36", surface: "#073642", accent: "#1a75b8" },
  },
];

export function normalizeMode(value: unknown): ThemeMode {
  return value === "light" || value === "dark" || value === "system"
    ? value
    : "system";
}

export function normalizePalette(value: unknown): ThemePaletteId {
  return THEME_PALETTES.some((p) => p.id === value)
    ? (value as ThemePaletteId)
    : "netease";
}

export function mediaQueryScheme(): ThemeScheme {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return "light";
  }
  return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

export function resolveScheme(mode: ThemeMode, systemScheme: ThemeScheme): ThemeScheme {
  return mode === "system" ? systemScheme : mode;
}

/** 将主题写到 <html>（data-theme / data-scheme / color-scheme），CSS 变量随之切换。 */
export function applyTheme(palette: ThemePaletteId, scheme: ThemeScheme): void {
  const root = document.documentElement;
  root.dataset.theme = palette;
  root.dataset.scheme = scheme;
  root.style.colorScheme = scheme;
}

function readMirror(key: string): string | null {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

export function writeMirror(palette: ThemePaletteId, mode: ThemeMode): void {
  try {
    window.localStorage.setItem(MIRROR_PALETTE_KEY, palette);
    window.localStorage.setItem(MIRROR_MODE_KEY, mode);
  } catch {
    // 无 localStorage 时忽略：SQLite 设置仍是持久化来源
  }
}

export function readMirrorTheme(): { palette: ThemePaletteId; mode: ThemeMode } {
  return {
    palette: normalizePalette(readMirror(MIRROR_PALETTE_KEY)),
    mode: normalizeMode(readMirror(MIRROR_MODE_KEY)),
  };
}

/**
 * 在 React 挂载前同步套用镜像主题，避免启动时先闪一下默认配色；
 * 随后由 theme store 从 SQLite 读取真实设置并校正。
 */
export function bootstrapTheme(): void {
  if (typeof document === "undefined") return;
  const { palette, mode } = readMirrorTheme();
  applyTheme(palette, resolveScheme(mode, mediaQueryScheme()));
}
