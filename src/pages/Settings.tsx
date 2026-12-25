import { useEffect, useState, type FormEvent } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  AudioLines,
  Bell,
  Captions,
  Check,
  CloudDownload,
  Database,
  Droplet,
  Keyboard,
  LogIn,
  LogOut,
  Monitor,
  MonitorPlay,
  Moon,
  Network,
  Palette,
  Pin,
  Radio,
  ShieldCheck,
  Sparkles,
  Sun,
  Trash2,
  Waves,
} from "lucide-react";
import {
  onSettingsChanged,
  tauri,
  type CacheKind,
  type LlmConfigView,
} from "../api/tauri";
import { PageHeader, PlaceholderCard } from "../components/PageHeader";
import { cn, formatBytes } from "../lib/format";
import { THEME_PALETTES, type ThemeMode, type ThemeSwatch } from "../lib/theme";
import { useAuthStore } from "../stores/auth";
import { useThemeStore } from "../stores/theme";

const QUALITY_OPTIONS = [
  { value: "standard", label: "标准（128k MP3）" },
  { value: "higher", label: "较高（192k MP3）" },
  { value: "exhigh", label: "极高（320k MP3）" },
  { value: "lossless", label: "无损（FLAC）" },
] as const;

const CACHE_LIMIT_OPTIONS = [
  { value: "512", label: "512 MB" },
  { value: "1024", label: "1 GB" },
  { value: "2048", label: "2 GB" },
  { value: "5120", label: "5 GB" },
  { value: "0", label: "不限制" },
] as const;

const FADE_OPTIONS = [
  { value: "0", label: "关闭（立即切换）" },
  { value: "500", label: "轻柔（0.5 秒）" },
  { value: "1000", label: "标准（1 秒）" },
  { value: "2000", label: "舒缓（2 秒）" },
  { value: "3000", label: "缓慢（3 秒）" },
] as const;

/** 读取并乐观更新单个 settings 键（共享 ["settings"] 查询缓存）。 */
function useSetting(key: string, fallback: string) {
  const queryClient = useQueryClient();
  const settings = useQuery({
    queryKey: ["settings"],
    queryFn: tauri.settingsGetAll,
  });
  const value = settings.data?.[key] ?? fallback;
  const update = async (next: string) => {
    queryClient.setQueryData<Record<string, string>>(["settings"], (old) => ({
      ...old,
      [key]: next,
    }));
    try {
      await tauri.settingsSet(key, next);
    } finally {
      void queryClient.invalidateQueries({ queryKey: ["settings"] });
    }
  };
  return [value, update] as const;
}

const MODE_OPTIONS: Array<{ value: ThemeMode; label: string; icon: typeof Monitor }> = [
  { value: "system", label: "跟随系统", icon: Monitor },
  { value: "light", label: "浅色", icon: Sun },
  { value: "dark", label: "深色", icon: Moon },
];

/** 用 CSS 变量对应的三种颜色画一个迷你界面缩略图 */
function MiniSwatch({ swatch }: { swatch: ThemeSwatch }) {
  return (
    <div
      className="relative flex h-11 flex-1 items-center gap-1.5 overflow-hidden rounded-md p-2"
      style={{ backgroundColor: swatch.bg }}
    >
      <div
        className="flex h-full w-1/3 flex-col gap-1 rounded-sm p-1"
        style={{ backgroundColor: swatch.surface }}
      >
        <span className="h-1 w-3/4 rounded-full opacity-40" style={{ backgroundColor: swatch.accent }} />
        <span className="h-1 w-1/2 rounded-full opacity-20" style={{ backgroundColor: swatch.accent }} />
      </div>
      <div
        className="flex h-full flex-1 flex-col justify-center gap-1 rounded-sm px-1.5"
        style={{ backgroundColor: swatch.surface }}
      >
        <span className="h-1.5 w-2/3 rounded-full opacity-70" style={{ backgroundColor: swatch.accent }} />
        <span className="h-1 w-full rounded-full opacity-20" style={{ backgroundColor: swatch.accent }} />
        <span
          className="mt-0.5 h-2.5 w-7 rounded-full"
          style={{ backgroundColor: swatch.accent }}
        />
      </div>
    </div>
  );
}

function AppearanceCard() {
  const mode = useThemeStore((s) => s.mode);
  const palette = useThemeStore((s) => s.palette);
  const systemScheme = useThemeStore((s) => s.systemScheme);
  const scheme = useThemeStore((s) => s.scheme);
  const setMode = useThemeStore((s) => s.setMode);
  const setPalette = useThemeStore((s) => s.setPalette);

  return (
    <PlaceholderCard title="外观与主题">
      <div className="flex flex-col gap-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-start gap-2">
            <Sun className="mt-0.5 size-4 shrink-0 text-accent" />
            <div>
              <div className="text-text">明暗模式</div>
              <div className="text-xs">
                跟随系统时随主机 / GNOME 的浅色、深色外观实时切换
                {mode === "system"
                  ? `（当前主机为${systemScheme === "dark" ? "深色" : "浅色"}）`
                  : `（当前生效：${scheme === "dark" ? "深色" : "浅色"}）`}
              </div>
            </div>
          </div>
          <div
            role="radiogroup"
            aria-label="明暗模式"
            className="flex shrink-0 rounded-lg border border-border bg-surface-2 p-0.5"
          >
            {MODE_OPTIONS.map(({ value, label, icon: Icon }) => {
              const active = mode === value;
              return (
                <button
                  key={value}
                  type="button"
                  role="radio"
                  aria-checked={active}
                  onClick={() => setMode(value)}
                  className={cn(
                    "flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs transition-colors",
                    active
                      ? "bg-accent text-white shadow-sm"
                      : "text-muted hover:bg-hover hover:text-text",
                  )}
                >
                  <Icon className="size-3.5" />
                  {label}
                </button>
              );
            })}
          </div>
        </div>

        <div className="border-t border-border/60 pt-3">
          <div className="mb-2.5 flex items-center gap-2">
            <Palette className="size-4 shrink-0 text-accent" />
            <div>
              <div className="text-text">配色方案</div>
              <div className="text-xs">
                内置常见配色，均支持浅色与深色外观；选择后立即生效并自动保存
              </div>
            </div>
          </div>
          <div
            role="radiogroup"
            aria-label="配色方案"
            className="grid gap-2.5 sm:grid-cols-2 lg:grid-cols-3"
          >
            {THEME_PALETTES.map((item) => {
              const active = palette === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  role="radio"
                  aria-checked={active}
                  aria-label={item.name}
                  onClick={() => setPalette(item.id)}
                  className={cn(
                    "group flex flex-col gap-2 rounded-xl border p-2.5 text-left transition-colors",
                    active
                      ? "border-accent bg-accent/5 ring-1 ring-accent"
                      : "border-border hover:border-accent/50 hover:bg-hover",
                  )}
                >
                  <div className="flex gap-1.5">
                    <MiniSwatch swatch={item.light} />
                    <MiniSwatch swatch={item.dark} />
                  </div>
                  <div className="flex items-center justify-between gap-2 px-0.5">
                    <div className="min-w-0">
                      <div className="truncate text-sm font-medium text-text">{item.name}</div>
                      <div className="truncate text-[11px] text-muted">
                        {item.hint}
                        {active ? " · 已启用" : ""}
                      </div>
                    </div>
                    <span
                      className={cn(
                        "flex size-5 shrink-0 items-center justify-center rounded-full border transition-colors",
                        active
                          ? "border-accent bg-accent text-white"
                          : "border-border text-transparent",
                      )}
                    >
                      <Check className="size-3" />
                    </span>
                  </div>
                </button>
              );
            })}
          </div>
        </div>
      </div>
    </PlaceholderCard>
  );
}

function PlaybackCard() {
  const [level, setLevel] = useSetting("audio_level", "exhigh");
  const [fadeMs, setFadeMs] = useSetting("audio_fade_ms", "1000");
  const [preload, setPreload] = useSetting("preload_enabled", "1");
  const preloadOn = !["0", "false", "off", "no"].includes(preload.trim().toLowerCase());
  const fadeValue = FADE_OPTIONS.some((option) => option.value === fadeMs) ? fadeMs : "1000";

  return (
    <PlaceholderCard title="播放与音质">
      <div className="flex flex-col gap-3">
        <div className="flex items-center justify-between gap-4">
          <div className="flex items-start gap-2">
            <AudioLines className="mt-0.5 size-4 shrink-0 text-accent" />
            <div>
              <div className="text-text">在线播放音质</div>
              <div className="text-xs">
                对下一首开始播放的曲目生效；无版权或非 VIP 曲目会自动切换为可播放的音质
              </div>
            </div>
          </div>
          <select
            value={level}
            onChange={(e) => void setLevel(e.target.value)}
            aria-label="在线播放音质"
            className="shrink-0 rounded-lg border border-border bg-surface-2 px-2.5 py-1.5 text-xs text-text outline-none focus:border-accent"
          >
            {QUALITY_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </div>

        <div className="flex items-center justify-between gap-4 border-t border-border/60 pt-3">
          <div className="flex items-start gap-2">
            <Waves className="mt-0.5 size-4 shrink-0 text-accent" />
            <div>
              <div className="text-text">歌曲渐入渐出</div>
              <div className="text-xs">
                切歌时新旧曲目交叉淡入淡出，暂停与继续播放也会平滑过渡
              </div>
            </div>
          </div>
          <select
            value={fadeValue}
            onChange={(e) => void setFadeMs(e.target.value)}
            aria-label="歌曲渐入渐出时长"
            className="shrink-0 rounded-lg border border-border bg-surface-2 px-2.5 py-1.5 text-xs text-text outline-none focus:border-accent"
          >
            {FADE_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </div>

        <div className="flex items-center justify-between gap-4 border-t border-border/60 pt-3">
          <div className="flex items-start gap-2">
            <CloudDownload className="mt-0.5 size-4 shrink-0 text-accent" />
            <div>
              <div className="text-text">预加载后续歌曲</div>
              <div className="text-xs">
                播放当前曲目时在后台提前下载队列中接下来的 2 首歌曲，切歌时无需等待；会占用部分网络与缓存空间
              </div>
            </div>
          </div>
          <Toggle
            checked={preloadOn}
            onChange={(next) => void setPreload(next ? "1" : "0")}
            label="预加载后续歌曲"
          />
        </div>

        <div className="border-t border-border/60 pt-3 text-xs text-muted">
          播放过的歌曲会缓存在本地，再次播放同一曲目与音质时直接读取，无需重新下载。
        </div>
      </div>
    </PlaceholderCard>
  );
}

function InfoRow({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-start justify-between gap-6 border-b border-border/60 py-2.5 last:border-b-0">
      <span className="shrink-0 text-muted">{label}</span>
      <span className="min-w-0 text-right font-mono text-xs break-all text-text">{value}</span>
    </div>
  );
}

function Toggle({
  checked,
  onChange,
  label,
  disabled,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={cn(
        "relative h-5 w-9 shrink-0 rounded-full border transition-colors disabled:opacity-50",
        checked ? "border-accent bg-accent" : "border-border bg-surface-2",
      )}
    >
      <span
        className={cn(
          "absolute top-0.5 size-4 rounded-full bg-white shadow-sm transition-all",
          checked ? "left-[18px]" : "left-0.5",
        )}
      />
    </button>
  );
}

function storageLabel(storage: string | null | undefined): string {
  if (storage === "keyring") return "系统钥匙串";
  if (storage === "file") return "本地文件（仅当前用户可读）";
  return "—";
}

function AccountCard() {
  const queryClient = useQueryClient();
  const session = useAuthStore((s) => s.session);
  const openLogin = useAuthStore((s) => s.openLogin);
  const logout = useAuthStore((s) => s.logout);

  const user = session?.user ?? null;
  const loggedIn = Boolean(session?.logged_in);

  const onLogout = async () => {
    await logout();
    queryClient.removeQueries({ queryKey: ["userPlaylists"] });
    queryClient.removeQueries({ queryKey: ["recommendSongs"] });
  };

  return (
    <PlaceholderCard title="账号">
      {loggedIn && user ? (
        <div className="flex flex-col gap-3">
          <div className="flex items-center gap-3">
            {user.avatar_url ? (
              <img
                src={user.avatar_url}
                alt={user.nickname}
                className="size-12 shrink-0 rounded-full object-cover"
              />
            ) : (
              <div className="size-12 shrink-0 rounded-full bg-surface-2" />
            )}
            <div className="min-w-0">
              <div className="truncate text-base font-semibold text-text">{user.nickname}</div>
              <div className="text-xs">
                UID {user.user_id}
                {user.vip_type > 0 ? " · 黑胶 VIP" : ""}
              </div>
            </div>
          </div>
          <div className="flex flex-col">
            <InfoRow label="登录凭据存储" value={storageLabel(session?.storage)} />
          </div>
          <div className="flex items-center justify-between gap-4 border-t border-border/60 pt-3">
            <div className="flex items-center gap-2 text-xs">
              <ShieldCheck className="size-4 text-emerald-500" />
              登录态仅保存在本机，用于访问个人歌单与每日推荐
            </div>
            <button
              type="button"
              onClick={() => void onLogout()}
              className="flex shrink-0 items-center gap-1.5 rounded-lg border border-border px-3 py-1.5 text-xs transition-colors hover:bg-hover"
            >
              <LogOut className="size-3.5" />
              退出登录
            </button>
          </div>
        </div>
      ) : (
        <div className="flex items-center justify-between gap-4">
          <div>
            <div className="text-text">未登录</div>
            <div className="text-xs">使用网易云音乐 App 扫码登录，登录态保存在系统钥匙串中</div>
          </div>
          <button
            type="button"
            onClick={openLogin}
            className="flex shrink-0 items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 text-xs font-medium text-white transition-colors hover:bg-accent-hover"
          >
            <LogIn className="size-3.5" />
            扫码登录
          </button>
        </div>
      )}
    </PlaceholderCard>
  );
}

function DesktopIntegrationCard() {
  const [lyricsVisible, setLyricsVisible] = useState(false);
  const [lyricsError, setLyricsError] = useState<string | null>(null);
  const [notifications, setNotifications] = useSetting("notifications_enabled", "1");
  const [lyricsPinned, setLyricsPinned] = useSetting("lyrics_always_on_top", "1");
  const [lyricsOpacity, setLyricsOpacity] = useSetting("lyrics_opacity", "100");
  const notificationsOn = !["0", "false"].includes(notifications.trim());
  const lyricsPinnedOn = !["0", "false", "off", "no"].includes(
    lyricsPinned.trim().toLowerCase(),
  );
  const parsedOpacity = Number(lyricsOpacity);
  const opacityValue = Number.isFinite(parsedOpacity)
    ? Math.min(100, Math.max(20, Math.round(parsedOpacity / 5) * 5))
    : 100;

  const toggleLyrics = async () => {
    try {
      setLyricsError(null);
      const visible = await tauri.lyricsToggle();
      setLyricsVisible(visible);
    } catch (err) {
      setLyricsError(String(err));
    }
  };

  return (
    <PlaceholderCard title="桌面集成">
      <div className="flex flex-col gap-3">
        <div className="flex items-center justify-between gap-4">
          <div className="flex items-center gap-2">
            <Captions className="size-4 shrink-0 text-accent" />
            <div>
              <div className="text-text">桌面歌词悬浮窗</div>
              <div className="text-xs">
                独立透明窗口，跟随播放进度显示当前歌词行与翻译；悬停歌词窗口可快速置顶或调节不透明度
              </div>
            </div>
          </div>
          <button
            type="button"
            onClick={() => void toggleLyrics()}
            className="shrink-0 rounded-lg bg-accent px-3 py-1.5 text-xs font-medium text-white transition-colors hover:bg-accent-hover"
          >
            {lyricsVisible ? "隐藏歌词" : "显示歌词"}
          </button>
        </div>
        {lyricsError ? <div className="text-xs text-accent">{lyricsError}</div> : null}

        <div className="flex items-center justify-between gap-4 border-t border-border/60 pt-3">
          <div className="flex items-center gap-2">
            <Pin className="size-4 shrink-0 text-accent" />
            <div>
              <div className="text-text">始终置顶</div>
              <div className="text-xs">
                保持歌词窗口显示在其他应用之上；关闭后可能被其他窗口遮挡
              </div>
            </div>
          </div>
          <Toggle
            checked={lyricsPinnedOn}
            onChange={(next) => void setLyricsPinned(next ? "1" : "0")}
            label="桌面歌词始终置顶"
          />
        </div>

        <div className="flex items-center justify-between gap-4 border-t border-border/60 pt-3">
          <div className="flex items-center gap-2">
            <Droplet className="size-4 shrink-0 text-accent" />
            <div>
              <div className="text-text">歌词不透明度</div>
              <div className="text-xs">数值越低越透明（20%–100%），修改后立即生效</div>
            </div>
          </div>
          <div className="flex shrink-0 items-center gap-2">
            <input
              type="range"
              min={20}
              max={100}
              step={5}
              value={opacityValue}
              onChange={(e) => void setLyricsOpacity(e.target.value)}
              aria-label="桌面歌词不透明度"
              className="w-36 cursor-pointer accent-[var(--accent)]"
            />
            <span className="w-10 text-right text-xs tabular-nums text-muted">
              {opacityValue}%
            </span>
          </div>
        </div>

        <div className="flex items-center justify-between gap-4 border-t border-border/60 pt-3">
          <div className="flex items-center gap-2">
            <Bell className="size-4 shrink-0 text-accent" />
            <div>
              <div className="text-text">切歌桌面通知</div>
              <div className="text-xs">新曲目开始播放时弹出系统通知（歌名 · 歌手 · 专辑）</div>
            </div>
          </div>
          <Toggle
            checked={notificationsOn}
            onChange={(next) => void setNotifications(next ? "1" : "0")}
            label="切歌桌面通知"
          />
        </div>

        <div className="flex items-center gap-2 border-t border-border/60 pt-3">
          <Radio className="size-4 shrink-0 text-muted" />
          <div>
            <div className="text-text">桌面媒体控制</div>
            <div className="text-xs">已启用 · 支持桌面媒体卡片、锁屏控制与媒体键</div>
          </div>
        </div>

        <div className="flex items-center gap-2 border-t border-border/60 pt-3">
          <Keyboard className="size-4 shrink-0 text-muted" />
          <div>
            <div className="text-text">全局快捷键（含媒体键）</div>
            <div className="text-xs">
              媒体键 播放/暂停、上一首、下一首、停止；备用组合键{" "}
              <code className="rounded bg-surface-2 px-1">Ctrl+Alt+Space</code>{" "}
              <code className="rounded bg-surface-2 px-1">Ctrl+Alt+←/→</code>{" "}
              <code className="rounded bg-surface-2 px-1">Ctrl+Alt+L</code>
              （桌面歌词）。若快捷键被系统占用，媒体键仍可通过桌面媒体控制生效
            </div>
          </div>
        </div>

        <div className="flex items-center gap-2 border-t border-border/60 pt-3">
          <MonitorPlay className="size-4 shrink-0 text-muted" />
          <div>
            <div className="text-text">关闭主窗口 → 最小化到托盘</div>
            <div className="text-xs">已启用；退出请使用托盘菜单「退出」</div>
          </div>
        </div>
      </div>
    </PlaceholderCard>
  );
}

function CacheCard() {
  const queryClient = useQueryClient();
  const [limit, setLimit] = useSetting("cache_limit_mb", "1024");
  const stats = useQuery({ queryKey: ["cacheStats"], queryFn: tauri.cacheStats });
  const [busy, setBusy] = useState<CacheKind | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const clear = async (kind: CacheKind) => {
    setBusy(kind);
    setError(null);
    setMessage(null);
    try {
      const next = await tauri.cacheClear(kind);
      queryClient.setQueryData(["cacheStats"], next);
      setMessage(
        kind === "audio"
          ? "已清理音频缓存"
          : kind === "cover"
            ? "已清理封面缓存"
            : "已清理全部缓存",
      );
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(null);
      void queryClient.invalidateQueries({ queryKey: ["cacheStats"] });
    }
  };

  const data = stats.data;

  return (
    <PlaceholderCard title="缓存管理">
      <div className="flex flex-col gap-3">
        <div className="flex flex-col">
          <InfoRow
            label="缓存总占用"
            value={data ? `${formatBytes(data.total_bytes)}（${data.audio_files + data.cover_files} 个文件）` : "—"}
          />
          <InfoRow
            label="音频缓存"
            value={data ? `${formatBytes(data.audio_bytes)} · ${data.audio_files} 首` : "—"}
          />
          <InfoRow
            label="封面缓存"
            value={data ? `${formatBytes(data.cover_bytes)} · ${data.cover_files} 个` : "—"}
          />
        </div>

        <div className="flex items-center justify-between gap-4 border-t border-border/60 pt-3">
          <div>
            <div className="flex items-center gap-2 text-text">
              <Database className="size-4 shrink-0 text-accent" />
              音频缓存上限
            </div>
            <div className="mt-0.5 text-xs">
              超出上限时按最久未使用顺序自动删除旧文件（保留约 80%）
            </div>
          </div>
          <select
            value={limit}
            onChange={(e) => void setLimit(e.target.value)}
            aria-label="音频缓存上限"
            className="shrink-0 rounded-lg border border-border bg-surface-2 px-2.5 py-1.5 text-xs text-text outline-none focus:border-accent"
          >
            {CACHE_LIMIT_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </div>

        <div className="flex flex-wrap items-center gap-2 border-t border-border/60 pt-3">
          <button
            type="button"
            disabled={busy !== null}
            onClick={() => void clear("audio")}
            className="flex items-center gap-1.5 rounded-lg border border-border px-3 py-1.5 text-xs transition-colors hover:bg-hover disabled:opacity-50"
          >
            <Trash2 className="size-3.5" />
            {busy === "audio" ? "清理中…" : "清理音频缓存"}
          </button>
          <button
            type="button"
            disabled={busy !== null}
            onClick={() => void clear("all")}
            className="flex items-center gap-1.5 rounded-lg border border-border px-3 py-1.5 text-xs transition-colors hover:bg-hover disabled:opacity-50"
          >
            <Trash2 className="size-3.5" />
            {busy === "all" ? "清理中…" : "清理全部缓存"}
          </button>
          {message ? <span className="text-xs text-emerald-500">{message}</span> : null}
          {error ? <span className="text-xs text-accent">{error}</span> : null}
        </div>
        <div className="border-t border-border/60 pt-3 text-xs text-muted">
          正在播放的曲目不受清理影响；已清理的曲目再次播放时会重新下载。
        </div>
      </div>
    </PlaceholderCard>
  );
}

function ProxyCard() {
  const queryClient = useQueryClient();
  const settings = useQuery({
    queryKey: ["settings"],
    queryFn: tauri.settingsGetAll,
  });
  const saved = settings.data?.proxy_url ?? "";
  const [input, setInput] = useState("");
  const [dirty, setDirty] = useState(false);
  const [saving, setSaving] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!dirty) setInput(saved);
  }, [saved, dirty]);

  const apply = async (value: string | null) => {
    setSaving(true);
    setError(null);
    setMessage(null);
    try {
      const normalized = await tauri.proxySet(value);
      queryClient.setQueryData<Record<string, string>>(["settings"], (old) => ({
        ...old,
        proxy_url: normalized ?? "",
      }));
      setInput(normalized ?? "");
      setDirty(false);
      setMessage(normalized ? `已保存：${normalized}` : "已恢复直连（不使用代理）");
      void queryClient.invalidateQueries({ queryKey: ["settings"] });
    } catch (err) {
      setError(String(err));
    } finally {
      setSaving(false);
    }
  };

  const onSubmit = (event: FormEvent) => {
    event.preventDefault();
    void apply(input.trim() ? input : null);
  };

  return (
    <PlaceholderCard title="网络代理">
      <form onSubmit={onSubmit} className="flex flex-col gap-3">
        <div className="flex items-start gap-2">
          <Network className="mt-0.5 size-4 shrink-0 text-accent" />
          <div>
            <div className="text-text">当前状态</div>
            <div className="text-xs">
              {saved ? (
                <>
                  使用代理 <code className="rounded bg-surface-2 px-1 text-text">{saved}</code>
                </>
              ) : (
                "直连（不使用代理）"
              )}
            </div>
          </div>
        </div>

        <div className="flex items-center gap-2 border-t border-border/60 pt-3">
          <input
            type="text"
            value={input}
            onChange={(e) => {
              setInput(e.target.value);
              setDirty(true);
              setError(null);
              setMessage(null);
            }}
            placeholder="http://127.0.0.1:7890 或 socks5://127.0.0.1:1080"
            aria-label="代理地址"
            spellCheck={false}
            className="min-w-0 flex-1 rounded-lg border border-border bg-surface-2 px-2.5 py-1.5 font-mono text-xs text-text outline-none placeholder:text-muted focus:border-accent"
          />
          <button
            type="submit"
            disabled={saving}
            className="shrink-0 rounded-lg bg-accent px-3 py-1.5 text-xs font-medium text-white transition-colors hover:bg-accent-hover disabled:opacity-50"
          >
            {saving ? "应用中…" : "保存并应用"}
          </button>
          <button
            type="button"
            disabled={saving || (!saved && !input)}
            onClick={() => void apply(null)}
            className="shrink-0 rounded-lg border border-border px-3 py-1.5 text-xs transition-colors hover:bg-hover disabled:opacity-50"
          >
            清除
          </button>
        </div>

        {error ? <div className="text-xs text-accent">{error}</div> : null}
        {message ? <div className="text-xs text-emerald-500">{message}</div> : null}

        <div className="border-t border-border/60 pt-3 text-xs text-muted">
          同时作用于在线音乐与音频下载；支持{" "}
          <code className="rounded bg-surface-2 px-1">http</code>{" "}
          <code className="rounded bg-surface-2 px-1">https</code>{" "}
          <code className="rounded bg-surface-2 px-1">socks5</code>{" "}
          <code className="rounded bg-surface-2 px-1">socks5h</code>
          ，保存后立即生效。
        </div>
      </form>
    </PlaceholderCard>
  );
}

function AiServiceCard() {
  const queryClient = useQueryClient();
  const configQuery = useQuery({
    queryKey: ["llmConfig"],
    queryFn: tauri.llmGetConfig,
  });
  const saved = configQuery.data;
  const [baseUrl, setBaseUrl] = useState("");
  const [model, setModel] = useState("");
  const [apiKey, setApiKey] = useState("");
  const [dirty, setDirty] = useState(false);
  const [busy, setBusy] = useState<"save" | "test" | "clear" | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!dirty && saved) {
      setBaseUrl(saved.base_url);
      setModel(saved.model);
    }
  }, [saved, dirty]);

  const ready = Boolean(saved?.base_url && saved?.model && saved?.has_api_key);

  /** 保存服务地址、模型与（可选）新密钥；返回最新配置。 */
  const saveAll = async (): Promise<LlmConfigView> => {
    let next: LlmConfigView;
    const trimmedKey = apiKey.trim();
    if (trimmedKey) {
      next = await tauri.llmSetApiKey(trimmedKey);
      queryClient.setQueryData(["llmConfig"], next);
    }
    next = await tauri.llmSetConfig(baseUrl, model);
    queryClient.setQueryData(["llmConfig"], next);
    setApiKey("");
    setDirty(false);
    return next;
  };

  const onSubmit = async (event: FormEvent) => {
    event.preventDefault();
    setBusy("save");
    setError(null);
    setMessage(null);
    try {
      await saveAll();
      setMessage("AI 服务配置已保存");
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(null);
    }
  };

  const onTest = async () => {
    setBusy("test");
    setError(null);
    setMessage(null);
    try {
      await saveAll();
      const reply = await tauri.llmTest();
      const short = reply.replace(/\s+/g, " ").trim().slice(0, 40);
      setMessage(
        !short || short.includes("连接成功")
          ? "连接成功，AI 服务已正常响应"
          : `连接成功：${short}`,
      );
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(null);
    }
  };

  const onClearKey = async () => {
    setBusy("clear");
    setError(null);
    setMessage(null);
    try {
      const next = await tauri.llmClearApiKey();
      queryClient.setQueryData(["llmConfig"], next);
      setApiKey("");
      setMessage("已清除保存的 API 密钥");
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(null);
    }
  };

  return (
    <PlaceholderCard title="AI 服务">
      <form onSubmit={(event) => void onSubmit(event)} className="flex flex-col gap-3">
        <div className="flex items-start gap-2">
          <Sparkles className="mt-0.5 size-4 shrink-0 text-accent" />
          <div>
            <div className="flex flex-wrap items-center gap-2 text-text">
              AI 推歌台服务
              <span
                className={cn(
                  "rounded-full px-2 py-0.5 text-[11px] font-medium",
                  ready
                    ? "bg-emerald-500/12 text-emerald-600"
                    : "bg-surface-2 text-muted",
                )}
              >
                {ready ? "已就绪" : "未配置"}
              </span>
            </div>
            <div className="mt-0.5 text-xs">
              用于理解你的音乐口味并挑选推荐歌曲。支持 DeepSeek、通义千问、Kimi、智谱、Ollama
              等常见兼容服务，填写对应的服务地址、模型名称与 API 密钥即可。
            </div>
          </div>
        </div>

        <div className="grid gap-3 border-t border-border/60 pt-3 sm:grid-cols-2">
          <label className="flex flex-col gap-1 text-xs">
            <span className="text-muted">服务地址</span>
            <input
              type="text"
              value={baseUrl}
              onChange={(e) => {
                setBaseUrl(e.target.value);
                setDirty(true);
                setError(null);
                setMessage(null);
              }}
              placeholder="例如 https://api.deepseek.com/v1"
              aria-label="AI 服务地址"
              spellCheck={false}
              className="rounded-lg border border-border bg-surface-2 px-2.5 py-1.5 font-mono text-xs text-text outline-none placeholder:text-muted focus:border-accent"
            />
          </label>
          <label className="flex flex-col gap-1 text-xs">
            <span className="text-muted">模型名称</span>
            <input
              type="text"
              value={model}
              onChange={(e) => {
                setModel(e.target.value);
                setDirty(true);
                setError(null);
                setMessage(null);
              }}
              placeholder="例如 deepseek-chat"
              aria-label="AI 模型名称"
              spellCheck={false}
              className="rounded-lg border border-border bg-surface-2 px-2.5 py-1.5 font-mono text-xs text-text outline-none placeholder:text-muted focus:border-accent"
            />
          </label>
        </div>

        <label className="flex flex-col gap-1 text-xs">
          <span className="text-muted">API 密钥</span>
          <input
            type="password"
            value={apiKey}
            onChange={(e) => {
              setApiKey(e.target.value);
              setError(null);
              setMessage(null);
            }}
            placeholder={
              saved?.has_api_key ? "已保存，如需更换请填写新的密钥" : "填写 AI 服务的 API 密钥"
            }
            aria-label="AI 服务 API 密钥"
            autoComplete="off"
            spellCheck={false}
            className="rounded-lg border border-border bg-surface-2 px-2.5 py-1.5 font-mono text-xs text-text outline-none placeholder:text-muted focus:border-accent"
          />
        </label>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="submit"
            disabled={busy !== null}
            className="rounded-lg bg-accent px-3 py-1.5 text-xs font-medium text-white transition-colors hover:bg-accent-hover disabled:opacity-50"
          >
            {busy === "save" ? "保存中…" : "保存"}
          </button>
          <button
            type="button"
            disabled={busy !== null}
            onClick={() => void onTest()}
            className="rounded-lg border border-border px-3 py-1.5 text-xs transition-colors hover:bg-hover disabled:opacity-50"
          >
            {busy === "test" ? "测试中…" : "保存并测试连接"}
          </button>
          {saved?.has_api_key ? (
            <button
              type="button"
              disabled={busy !== null}
              onClick={() => void onClearKey()}
              className="flex items-center gap-1.5 rounded-lg border border-border px-3 py-1.5 text-xs transition-colors hover:bg-hover disabled:opacity-50"
            >
              <Trash2 className="size-3.5" />
              {busy === "clear" ? "清除中…" : "清除密钥"}
            </button>
          ) : null}
        </div>

        {error ? <div className="text-xs text-accent">{error}</div> : null}
        {message ? <div className="text-xs text-emerald-500">{message}</div> : null}

        <div className="border-t border-border/60 pt-3 text-xs text-muted">
          密钥仅保存在本机系统钥匙串中；使用 AI 推歌台时，你选择的歌单、歌曲信息与喜欢/不喜欢反馈会发送给所配置的服务用于生成推荐。
        </div>
      </form>
    </PlaceholderCard>
  );
}

export function Settings() {
  const queryClient = useQueryClient();
  const appInfo = useQuery({
    queryKey: ["appInfo"],
    queryFn: tauri.appInfo,
  });

  // 歌词窗口工具栏修改设置时，同步刷新设置页的显示值
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void onSettingsChanged(() => {
      void queryClient.invalidateQueries({ queryKey: ["settings"] });
    })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [queryClient]);

  return (
    <div className="mx-auto max-w-5xl px-8 py-8">
      <PageHeader title="设置" description="账号、外观与主题、播放与音质、AI 服务、桌面集成、缓存与网络代理" />

      <div className="mb-4">
        <AccountCard />
      </div>

      <div className="mb-4">
        <AppearanceCard />
      </div>

      <div className="mb-4">
        <PlaybackCard />
      </div>

      <div className="mb-4">
        <AiServiceCard />
      </div>

      <div className="mb-4">
        <DesktopIntegrationCard />
      </div>

      <div className="mb-4 grid gap-4 lg:grid-cols-2">
        <CacheCard />
        <ProxyCard />
      </div>

      <div className="grid gap-4 lg:grid-cols-2">
        <PlaceholderCard title="关于">
          <div className="flex flex-col">
            <InfoRow label="应用名称" value={appInfo.data?.name ?? "—"} />
            <InfoRow label="版本" value={appInfo.data?.version ?? "—"} />
            <InfoRow label="显示环境" value={appInfo.data?.session_type ?? "—"} />
          </div>
        </PlaceholderCard>

        <PlaceholderCard title="数据位置">
          <div className="flex flex-col">
            <InfoRow label="配置" value={appInfo.data?.config_dir ?? "—"} />
            <InfoRow label="数据" value={appInfo.data?.data_dir ?? "—"} />
            <InfoRow label="缓存" value={appInfo.data?.cache_dir ?? "—"} />
          </div>
        </PlaceholderCard>
      </div>

    </div>
  );
}
