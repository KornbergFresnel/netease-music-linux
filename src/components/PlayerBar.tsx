import { useEffect, useState, type ReactNode } from "react";
import {
  Captions,
  Heart,
  Music2,
  Pause,
  Play,
  Repeat,
  Repeat1,
  ScrollText,
  Shuffle,
  SkipBack,
  SkipForward,
  Volume2,
  VolumeX,
} from "lucide-react";
import { tauri } from "../api/tauri";
import { cn, formatDuration } from "../lib/format";
import { useLikedIds, useLikeSong } from "../lib/likes";
import { useAuthStore } from "../stores/auth";
import { usePlayerStore } from "../stores/player";
import { useUiStore } from "../stores/ui";

function IconButton({
  label,
  active,
  onClick,
  children,
  className,
}: {
  label: string;
  active?: boolean;
  onClick?: () => void;
  children: ReactNode;
  className?: string;
}) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      onClick={onClick}
      className={cn(
        "flex items-center justify-center rounded-full p-1.5 transition-colors hover:bg-hover",
        active ? "text-accent" : "text-text",
        className,
      )}
    >
      {children}
    </button>
  );
}

export function PlayerBar() {
  const state = usePlayerStore((s) => s.state);
  const togglePlay = usePlayerStore((s) => s.togglePlay);
  const next = usePlayerStore((s) => s.next);
  const prev = usePlayerStore((s) => s.prev);
  const seek = usePlayerStore((s) => s.seek);
  const setVolume = usePlayerStore((s) => s.setVolume);
  const toggleShuffle = usePlayerStore((s) => s.toggleShuffle);
  const cycleRepeat = usePlayerStore((s) => s.cycleRepeat);
  const page = useUiStore((s) => s.page);
  const openLyrics = useUiStore((s) => s.openLyrics);
  const loggedIn = Boolean(useAuthStore((s) => s.session?.logged_in));
  const likedIds = useLikedIds();
  const likeMutation = useLikeSong();

  const status = state?.status ?? "idle";
  const isPlaying = status === "playing";
  const isBuffering = status === "buffering";
  const isError = status === "error";
  const duration = state?.duration_ms ?? 0;
  const position = state?.position_ms ?? 0;
  const volume = state?.volume ?? 0.8;
  const muted = state?.muted ?? false;
  const repeat = state?.repeat_mode ?? "off";
  const shuffle = state?.shuffle ?? false;
  const track = state?.track ?? null;
  const error = state?.error ?? null;
  const canLike = loggedIn && track != null && !track.local_path;
  const liked = track ? (likedIds.data ?? []).includes(track.id) : false;

  // 拖动进度条时先用本地值，松手后再 Seek，避免与 250ms 状态推送互相拉扯
  const [dragMs, setDragMs] = useState<number | null>(null);
  useEffect(() => setDragMs(null), [track?.id]);

  const shownPosition = dragMs ?? position;
  const commitDrag = () => {
    if (dragMs == null) return;
    const target = dragMs;
    setDragMs(null);
    void seek(target);
  };

  const toggleLyrics = () => {
    void tauri.lyricsToggle();
  };

  return (
    <footer className="grid h-20 shrink-0 grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] items-center gap-4 border-t border-border bg-player px-4">
      {/* 左：曲目信息（点击打开歌词页） */}
      <div className="flex min-w-0 items-center gap-2">
      <button
        type="button"
        disabled={!track}
        onClick={openLyrics}
        title={track ? "查看歌词" : undefined}
        className="group flex min-w-0 flex-1 items-center gap-3 text-left disabled:cursor-default"
      >
        <div className="flex size-12 shrink-0 items-center justify-center overflow-hidden rounded-lg bg-surface-2">
          {track?.cover_url ? (
            <img src={track.cover_url} alt="" className="size-full object-cover" />
          ) : (
            <Music2 className="size-5 text-muted" />
          )}
        </div>
        <div className="min-w-0">
          <div
            className={cn(
              "truncate text-sm font-medium transition-colors",
              track && "group-hover:text-accent",
            )}
          >
            {track ? track.name : "未在播放"}
          </div>
          <div
            title={isError && error ? error : undefined}
            className={cn(
              "truncate text-xs",
              isError ? "text-red-400" : isBuffering ? "text-accent" : "text-muted",
            )}
          >
            {isError
              ? (error ?? "播放失败")
              : isBuffering
                ? "缓冲中…"
                : track
                  ? `${track.artists} · ${track.album}`
                  : "从歌单或搜索中选择歌曲开始播放"}
          </div>
        </div>
      </button>
      {canLike && track ? (
        <IconButton
          label={liked ? "取消喜欢" : "喜欢"}
          active={liked}
          onClick={() => likeMutation.mutate({ trackId: track.id, like: !liked })}
          className={cn("shrink-0", !liked && "text-muted hover:text-accent")}
        >
          <Heart className="size-4" fill={liked ? "currentColor" : "none"} />
        </IconButton>
      ) : null}
      </div>

      {/* 中：控制按钮 + 进度条 */}
      <div className="flex w-[min(36rem,42vw)] flex-col items-center gap-1">
        <div className="flex items-center gap-2">
          <IconButton label="随机播放" active={shuffle} onClick={() => void toggleShuffle()}>
            <Shuffle className="size-4" />
          </IconButton>
          <IconButton label="上一首" onClick={() => void prev()}>
            <SkipBack className="size-5" />
          </IconButton>
          <button
            type="button"
            title={isPlaying ? "暂停" : "播放"}
            aria-label={isPlaying ? "暂停" : "播放"}
            onClick={() => void togglePlay()}
            className="flex size-10 items-center justify-center rounded-full bg-accent text-white shadow-sm transition-colors hover:bg-accent-hover"
          >
            {isBuffering ? (
              <div className="size-4 animate-spin rounded-full border-2 border-white/40 border-t-white" />
            ) : isPlaying ? (
              <Pause className="size-5" fill="currentColor" />
            ) : (
              <Play className="ml-0.5 size-5" fill="currentColor" />
            )}
          </button>
          <IconButton label="下一首" onClick={() => void next()}>
            <SkipForward className="size-5" />
          </IconButton>
          <IconButton
            label={repeat === "one" ? "单曲循环" : repeat === "all" ? "列表循环" : "不循环"}
            active={repeat !== "off"}
            onClick={() => void cycleRepeat()}
          >
            {repeat === "one" ? <Repeat1 className="size-4" /> : <Repeat className="size-4" />}
          </IconButton>
        </div>

        <div className="flex w-full items-center gap-2 text-[11px] tabular-nums text-muted">
          <span className="w-9 text-right">{formatDuration(shownPosition)}</span>
          <input
            type="range"
            min={0}
            max={Math.max(duration, 1)}
            step={250}
            value={Math.min(shownPosition, Math.max(duration, 1))}
            disabled={!track || duration === 0}
            onChange={(e) => setDragMs(Number(e.target.value))}
            onPointerUp={commitDrag}
            onKeyUp={commitDrag}
            onBlur={commitDrag}
            className="h-1 min-w-0 flex-1 cursor-pointer disabled:cursor-default"
            aria-label="播放进度"
          />
          <span className="w-9">{formatDuration(duration)}</span>
        </div>
      </div>

      {/* 右：音量 / 歌词 / 桌面歌词 */}
      <div className="flex items-center justify-end gap-2">
        <button
          type="button"
          title={muted ? "取消静音" : "音量"}
          className="rounded-full p-1.5 hover:bg-hover"
          onClick={() => void setVolume(muted ? Math.max(volume, 0.5) : 0)}
        >
          {muted || volume === 0 ? <VolumeX className="size-4" /> : <Volume2 className="size-4" />}
        </button>
        <input
          type="range"
          min={0}
          max={1}
          step={0.01}
          value={volume}
          onChange={(e) => void setVolume(Number(e.target.value))}
          className="h-1 w-24 cursor-pointer"
          aria-label="音量"
        />
        <button
          type="button"
          title="打开歌词页"
          aria-label="歌词"
          disabled={!track}
          onClick={openLyrics}
          className={cn(
            "ml-1 flex items-center gap-1.5 rounded-lg px-2 py-1.5 text-xs transition-colors hover:bg-hover disabled:cursor-default disabled:opacity-50",
            page === "lyrics" ? "text-accent" : "text-text",
          )}
        >
          <ScrollText className="size-4" />
          <span className="hidden xl:inline">歌词</span>
        </button>
        <button
          type="button"
          title="显示 / 隐藏桌面歌词"
          aria-label="桌面歌词"
          onClick={toggleLyrics}
          className="flex items-center gap-1.5 rounded-lg px-2 py-1.5 text-xs text-text transition-colors hover:bg-hover"
        >
          <Captions className="size-4" />
          <span className="hidden xl:inline">桌面歌词</span>
        </button>
      </div>
    </footer>
  );
}
