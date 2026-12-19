import { useEffect, useMemo, useState } from "react";
import { onPlayerState, tauri, type Lyric, type PlayerState } from "../../api/tauri";
import { findCurrentLineIndex, parseLrc } from "../../lib/lyric";

type LyricLoadStatus = "idle" | "loading" | "ready" | "error";

/**
 * 桌面歌词独立窗口（desktop-lyrics.html）。
 * 透明无边框置顶；通过 data-tauri-drag-region 拖动位置。
 * 跟随播放进度显示当前歌词行（含翻译）与下一行预告。
 */
export function DesktopLyrics() {
  const [state, setState] = useState<PlayerState | null>(null);
  const [lyric, setLyric] = useState<Lyric | null>(null);
  const [lyricStatus, setLyricStatus] = useState<LyricLoadStatus>("idle");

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

    return () => {
      disposed = true;
      unlisteners.forEach((unlisten) => unlisten());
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

  return (
    <div
      data-tauri-drag-region
      className="flex h-full w-full cursor-move flex-col items-center justify-center gap-1 bg-transparent px-8 text-center select-none"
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
  );
}
