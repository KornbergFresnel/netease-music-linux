import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type FocusEvent as ReactFocusEvent,
  type MouseEvent as ReactMouseEvent,
} from "react";
import { Droplet, Pin, PinOff, X } from "lucide-react";
import {
  onPlayerState,
  onSettingsChanged,
  tauri,
  type Lyric,
  type PlayerState,
} from "../../api/tauri";
import { findCurrentLineIndex, parseLrc } from "../../lib/lyric";

type LyricLoadStatus = "idle" | "loading" | "ready" | "error";

const ALWAYS_ON_TOP_KEY = "lyrics_always_on_top";
const OPACITY_KEY = "lyrics_opacity";
const MIN_OPACITY = 20;
const MAX_OPACITY = 100;
/** 鼠标靠近歌词内容多少像素以内才显示工具栏 */
const CONTENT_NEAR_X = 96;
const CONTENT_NEAR_Y = 56;
/** 工具栏无操作后自动隐藏的延时（毫秒） */
const TOOLBAR_IDLE_HIDE_MS = 2800;

function parseEnabled(value: string | undefined): boolean {
  if (value === undefined) return true;
  return !["0", "false", "off", "no"].includes(value.trim().toLowerCase());
}

function clampOpacity(value: number): number {
  if (!Number.isFinite(value)) return MAX_OPACITY;
  const rounded = Math.round(value / 5) * 5;
  return Math.min(MAX_OPACITY, Math.max(MIN_OPACITY, rounded));
}

/**
 * 桌面歌词独立窗口（desktop-lyrics.html）。
 * 透明无边框置顶；通过 data-tauri-drag-region 拖动位置。
 * 跟随播放进度显示当前歌词行（含翻译）与下一行预告。
 * 鼠标悬停时右上角显示工具栏：始终置顶开关、不透明度滑块与隐藏按钮。
 */
export function DesktopLyrics() {
  const [state, setState] = useState<PlayerState | null>(null);
  const [lyric, setLyric] = useState<Lyric | null>(null);
  const [lyricStatus, setLyricStatus] = useState<LyricLoadStatus>("idle");
  const [opacity, setOpacity] = useState(MAX_OPACITY);
  const [pinned, setPinned] = useState(true);
  const [toolbarVisible, setToolbarVisible] = useState(false);

  const contentRef = useRef<HTMLDivElement>(null);
  const toolbarRef = useRef<HTMLDivElement>(null);
  const hideTimerRef = useRef<number | null>(null);
  const idleTimerRef = useRef<number | null>(null);
  const lastPointerRef = useRef<{ x: number; y: number } | null>(null);

  useEffect(() => {
    document.documentElement.classList.add("lyrics-window");
    const unlisteners: Array<() => void> = [];
    let disposed = false;

    void tauri.playerGetState().then((next) => {
      if (!disposed) setState(next);
    });
    void onPlayerState((next) => setState(next)).then((unlisten) => {
      if (disposed) unlisten();
      else unlisteners.push(unlisten);
    });

    // 读取桌面歌词外观设置，并监听设置页 / 本窗口工具栏的修改
    void tauri
      .settingsGetAll()
      .then((settings) => {
        if (disposed) return;
        setPinned(parseEnabled(settings[ALWAYS_ON_TOP_KEY]));
        setOpacity(clampOpacity(Number(settings[OPACITY_KEY] ?? MAX_OPACITY)));
      })
      .catch(() => {});
    void onSettingsChanged(({ key, value }) => {
      if (disposed) return;
      if (key === ALWAYS_ON_TOP_KEY) setPinned(parseEnabled(value));
      else if (key === OPACITY_KEY) setOpacity(clampOpacity(Number(value)));
    }).then((unlisten) => {
      if (disposed) unlisten();
      else unlisteners.push(unlisten);
    });

    return () => {
      disposed = true;
      unlisteners.forEach((unlisten) => unlisten());
      if (hideTimerRef.current != null) window.clearTimeout(hideTimerRef.current);
      if (idleTimerRef.current != null) window.clearTimeout(idleTimerRef.current);
      document.documentElement.classList.remove("lyrics-window");
    };
  }, []);

  const trackId = state?.track?.id ?? null;

  // 曲目变化时拉取歌词（LRC + 翻译）
  useEffect(() => {
    if (trackId == null) {
      setLyric(null);
      setLyricStatus("idle");
      return;
    }
    let cancelled = false;
    setLyric(null);
    setLyricStatus("loading");
    void tauri
      .ncmLyric(trackId)
      .then((data) => {
        if (cancelled) return;
        setLyric(data);
        setLyricStatus("ready");
      })
      .catch(() => {
        if (cancelled) return;
        setLyric(null);
        setLyricStatus("error");
      });
    return () => {
      cancelled = true;
    };
  }, [trackId]);

  const lines = useMemo(
    () => (lyric ? parseLrc(lyric.lrc, lyric.tlyric) : []),
    [lyric],
  );

  const track = state?.track ?? null;
  const status = state?.status ?? "idle";
  const index = findCurrentLineIndex(lines, state?.position_ms ?? 0);
  const current = index >= 0 ? lines[index] : null;
  const nextLine = index + 1 < lines.length ? lines[index + 1] : null;

  let mainLine: string;
  if (!track) {
    mainLine = "桌面歌词 · 等待播放";
  } else if (status === "buffering" && lines.length === 0) {
    mainLine = "♪ 歌词加载中… ♪";
  } else if (current) {
    mainLine = current.text;
  } else if (lyricStatus === "loading") {
    mainLine = "♪ 歌词加载中… ♪";
  } else if (lyricStatus === "ready") {
    mainLine = lines.length === 0 ? "♪ 纯音乐，请欣赏 ♪" : "♪";
  } else {
    mainLine = "♪ 暂无歌词 ♪";
  }

  const updateOpacity = (next: number) => {
    const value = clampOpacity(next);
    setOpacity(value);
    void tauri.settingsSet(OPACITY_KEY, String(value)).catch(() => {});
  };

  const togglePinned = () => {
    const next = !pinned;
    setPinned(next);
    void tauri.settingsSet(ALWAYS_ON_TOP_KEY, next ? "1" : "0").catch(() => {});
  };

  const hideLyrics = () => {
    void tauri.lyricsToggle().catch(() => {});
  };

  // ---- 悬停工具栏：仅在鼠标靠近歌词或工具栏时显示，自动隐藏 ----

  const insideExpanded = (
    el: HTMLElement | null,
    x: number,
    y: number,
    padX: number,
    padY: number,
  ) => {
    if (!el) return false;
    const rect = el.getBoundingClientRect();
    if (rect.width === 0 || rect.height === 0) return false;
    return (
      x >= rect.left - padX &&
      x <= rect.right + padX &&
      y >= rect.top - padY &&
      y <= rect.bottom + padY
    );
  };

  const pointerOverToolbar = (x: number, y: number) =>
    insideExpanded(toolbarRef.current, x, y, 24, 16);

  const clearHideTimer = () => {
    if (hideTimerRef.current != null) {
      window.clearTimeout(hideTimerRef.current);
      hideTimerRef.current = null;
    }
  };

  const clearIdleTimer = () => {
    if (idleTimerRef.current != null) {
      window.clearTimeout(idleTimerRef.current);
      idleTimerRef.current = null;
    }
  };

  const scheduleHide = (delay: number) => {
    clearHideTimer();
    hideTimerRef.current = window.setTimeout(() => {
      hideTimerRef.current = null;
      setToolbarVisible(false);
      const active = document.activeElement;
      if (active instanceof HTMLElement && toolbarRef.current?.contains(active)) {
        active.blur();
      }
    }, delay);
  };

  const scheduleIdleHide = () => {
    clearIdleTimer();
    idleTimerRef.current = window.setTimeout(() => {
      idleTimerRef.current = null;
      const pointer = lastPointerRef.current;
      const focusInToolbar = toolbarRef.current?.contains(document.activeElement) ?? false;
      if ((pointer && pointerOverToolbar(pointer.x, pointer.y)) || focusInToolbar) {
        scheduleIdleHide();
        return;
      }
      setToolbarVisible(false);
    }, TOOLBAR_IDLE_HIDE_MS);
  };

  const handleMouseMove = (event: ReactMouseEvent<HTMLDivElement>) => {
    const x = event.clientX;
    const y = event.clientY;
    lastPointerRef.current = { x, y };
    const nearContent = insideExpanded(
      contentRef.current,
      x,
      y,
      CONTENT_NEAR_X,
      CONTENT_NEAR_Y,
    );
    if (nearContent || pointerOverToolbar(x, y)) {
      clearHideTimer();
      setToolbarVisible(true);
      scheduleIdleHide();
    } else {
      clearIdleTimer();
      scheduleHide(280);
    }
  };

  const handleMouseLeave = () => {
    lastPointerRef.current = null;
    clearIdleTimer();
    scheduleHide(160);
  };

  const handleToolbarFocus = () => {
    clearHideTimer();
    setToolbarVisible(true);
    scheduleIdleHide();
  };

  const handleToolbarBlur = (event: ReactFocusEvent<HTMLDivElement>) => {
    const next = event.relatedTarget as Node | null;
    if (next && toolbarRef.current?.contains(next)) return;
    const pointer = lastPointerRef.current;
    if (!pointer || !pointerOverToolbar(pointer.x, pointer.y)) {
      clearIdleTimer();
      scheduleHide(200);
    }
  };

  return (
    <div
      data-tauri-drag-region
      onMouseMove={handleMouseMove}
      onMouseLeave={handleMouseLeave}
      className="relative flex h-full w-full cursor-move flex-col items-center justify-center bg-transparent px-8 text-center select-none"
    >
      <div
        ref={contentRef}
        data-tauri-drag-region
        className="flex max-w-full flex-col items-center justify-center gap-1 transition-opacity duration-150"
        style={{ opacity: opacity / 100 }}
      >
        <div
          data-tauri-drag-region
          className="max-w-full truncate text-xs font-medium text-white/80 drop-shadow-[0_1px_4px_rgba(0,0,0,0.9)]"
        >
          {track ? `${track.name} - ${track.artists}` : "未在播放"}
        </div>
        <div
          data-tauri-drag-region
          className="max-w-full truncate text-2xl font-bold tracking-wide text-white drop-shadow-[0_2px_8px_rgba(0,0,0,0.95)]"
        >
          {mainLine}
        </div>
        {current?.translation ? (
          <div
            data-tauri-drag-region
            className="max-w-full truncate text-base font-medium text-amber-200 drop-shadow-[0_1px_6px_rgba(0,0,0,0.95)]"
          >
            {current.translation}
          </div>
        ) : null}
        {nextLine ? (
          <div
            data-tauri-drag-region
            className="max-w-full truncate text-xs text-white/60 drop-shadow-[0_1px_3px_rgba(0,0,0,0.9)]"
          >
            {nextLine.text}
          </div>
        ) : null}
      </div>

      {/* 悬停工具栏：始终置顶 / 不透明度 / 隐藏（鼠标靠近歌词时显示，移开自动隐藏） */}
      <div
        ref={toolbarRef}
        data-visible={toolbarVisible}
        onFocusCapture={handleToolbarFocus}
        onBlurCapture={handleToolbarBlur}
        className={`absolute top-1.5 right-3 flex cursor-default items-center gap-1.5 rounded-full bg-black/60 px-2 py-1 text-white shadow-lg backdrop-blur-sm transition-opacity duration-200 ${
          toolbarVisible ? "pointer-events-auto opacity-100" : "pointer-events-none opacity-0"
        }`}
      >
        <button
          type="button"
          onClick={togglePinned}
          title={pinned ? "取消始终置顶" : "始终置顶"}
          aria-label={pinned ? "取消始终置顶" : "始终置顶"}
          aria-pressed={pinned}
          className={`flex size-6 items-center justify-center rounded-full transition-colors hover:bg-white/20 ${
            pinned ? "text-white" : "text-white/55"
          }`}
        >
          {pinned ? <Pin className="size-3.5" /> : <PinOff className="size-3.5" />}
        </button>
        <Droplet className="size-3.5 shrink-0 text-white/70" aria-hidden="true" />
        <input
          type="range"
          min={MIN_OPACITY}
          max={MAX_OPACITY}
          step={5}
          value={opacity}
          onChange={(event) => updateOpacity(Number(event.target.value))}
          aria-label="桌面歌词不透明度"
          title="不透明度"
          className="h-1 w-20 cursor-pointer accent-white"
        />
        <span className="w-9 text-right text-[11px] tabular-nums text-white/80">
          {opacity}%
        </span>
        <button
          type="button"
          onClick={hideLyrics}
          title="隐藏桌面歌词"
          aria-label="隐藏桌面歌词"
          className="flex size-6 items-center justify-center rounded-full text-white/70 transition-colors hover:bg-white/20 hover:text-white"
        >
          <X className="size-3.5" />
        </button>
      </div>
    </div>
  );
}
