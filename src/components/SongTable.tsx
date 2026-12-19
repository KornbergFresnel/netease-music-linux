import { useState } from "react";
import { Heart, ListPlus, Play, Trash2, Volume2 } from "lucide-react";
import type { Song } from "../api/tauri";
import { cn, formatDuration } from "../lib/format";
import { useLikedIds, useLikeSong } from "../lib/likes";
import { playSongs } from "../lib/play";
import { useAuthStore } from "../stores/auth";
import { usePlayerStore } from "../stores/player";
import { AddToPlaylistDialog } from "./AddToPlaylistDialog";

/**
 * 歌曲列表：点击任意一行以该曲目为起点替换播放队列。
 * `offset` 用于分页场景显示连续序号；登录后每行提供红心与「添加到歌单」操作；
 * 传入 `onRemoveTrack` 时（歌单详情页）额外显示「从歌单移除」。
 */
export function SongTable({
  songs,
  offset = 0,
  showAlbum = true,
  showCover = false,
  onRemoveTrack,
  removeLabel = "从歌单移除",
  onPlay,
}: {
  songs: Song[];
  offset?: number;
  showAlbum?: boolean;
  showCover?: boolean;
  onRemoveTrack?: (song: Song) => void;
  removeLabel?: string;
  /** 覆盖默认播放行为（私人 FM 页用于同步 FM 播放状态） */
  onPlay?: (index: number) => void;
}) {
  const currentTrackId = usePlayerStore((s) => s.state?.track?.id ?? null);
  const loggedIn = Boolean(useAuthStore((s) => s.session?.logged_in));
  const likedQuery = useLikedIds();
  const likeMutation = useLikeSong();
  const [addSong, setAddSong] = useState<Song | null>(null);

  if (songs.length === 0) {
    return (
      <div className="px-6 py-10 text-center text-sm text-muted">暂无曲目</div>
    );
  }

  const likedSet = new Set(likedQuery.data ?? []);

  const onPlayRow = (index: number) => {
    if (onPlay) {
      onPlay(index);
      return;
    }
    void playSongs(songs, index).catch((err) => console.error("playSongs failed:", err));
  };

  return (
    <div className="flex flex-col">
      {songs.map((song, index) => {
        const active = currentTrackId === song.id;
        const liked = likedSet.has(song.id);
        const likePending =
          likeMutation.isPending && likeMutation.variables?.trackId === song.id;
        return (
          <div
            key={`${song.id}-${index}`}
            className={cn(
              "group relative grid grid-cols-[2rem_minmax(0,1fr)_auto] items-center gap-2 rounded-lg px-2 py-2 text-sm transition-colors hover:bg-hover md:gap-3 md:grid-cols-[2rem_minmax(0,2fr)_minmax(0,1.2fr)_auto]",
              active && "text-accent",
            )}
          >
            {/* 整行点击播放（位于内容下层，右侧操作按钮浮在上层） */}
            <button
              type="button"
              aria-label={`播放 ${song.name}`}
              onClick={() => onPlayRow(index)}
              className="absolute inset-0 rounded-lg focus:outline-none focus-visible:ring-1 focus-visible:ring-accent"
            />

            {/* 序号 / 播放按钮 */}
            <span className="pointer-events-none relative flex size-6 items-center justify-end text-xs tabular-nums text-muted">
              {active ? (
                <Volume2 className="size-4 text-accent" />
              ) : (
                <>
                  <span className="group-hover:hidden">{offset + index + 1}</span>
                  <Play className="hidden size-4 text-text group-hover:block" fill="currentColor" />
                </>
              )}
            </span>

            {/* 封面（可选）+ 歌名 / 歌手 */}
            <span className="pointer-events-none relative flex min-w-0 items-center gap-3">
              {showCover ? (
                song.cover_url ? (
                  <img
                    src={song.cover_url}
                    alt=""
                    loading="lazy"
                    className="size-10 shrink-0 rounded-md object-cover"
                  />
                ) : (
                  <span className="size-10 shrink-0 rounded-md bg-surface-2" />
                )
              ) : null}
              <span className="min-w-0">
                <span className="flex min-w-0 items-center gap-1.5">
                  <span className="truncate font-medium">{song.name}</span>
                  {song.alias ? (
                    <span className="hidden truncate text-xs text-muted lg:inline">
                      ({song.alias})
                    </span>
                  ) : null}
                  {song.fee === 1 ? (
                    <span className="shrink-0 rounded border border-amber-500/50 px-1 text-[10px] leading-4 text-amber-500">
                      VIP
                    </span>
                  ) : null}
                </span>
                <span className="block truncate text-xs text-muted">{song.artists}</span>
              </span>
            </span>

            {/* 专辑 */}
            {showAlbum ? (
              <span className="pointer-events-none relative hidden min-w-0 truncate text-xs text-muted md:block">
                {song.album}
              </span>
            ) : null}

            {/* 操作按钮 + 时长 */}
            <span className="relative z-10 flex items-center justify-end gap-0.5">
              {loggedIn ? (
                <button
                  type="button"
                  title={liked ? "取消喜欢" : "喜欢"}
                  aria-label={liked ? "取消喜欢" : "喜欢"}
                  aria-pressed={liked}
                  disabled={likePending}
                  onClick={() => likeMutation.mutate({ trackId: song.id, like: !liked })}
                  className={cn(
                    "rounded-full p-1.5 transition-colors hover:bg-surface-2 disabled:opacity-50",
                    liked ? "text-accent" : "text-muted hover:text-accent",
                  )}
                >
                  <Heart className="size-4" fill={liked ? "currentColor" : "none"} />
                </button>
              ) : null}
              {loggedIn ? (
                <button
                  type="button"
                  title="添加到歌单"
                  aria-label="添加到歌单"
                  onClick={() => setAddSong(song)}
                  className="rounded-full p-1.5 text-muted opacity-0 transition-all hover:bg-surface-2 hover:text-text focus-visible:opacity-100 group-hover:opacity-100"
                >
                  <ListPlus className="size-4" />
                </button>
              ) : null}
              {onRemoveTrack ? (
                <button
                  type="button"
                  title={removeLabel}
                  aria-label={removeLabel}
                  onClick={() => onRemoveTrack(song)}
                  className="rounded-full p-1.5 text-muted opacity-0 transition-all hover:bg-surface-2 hover:text-red-400 focus-visible:opacity-100 group-hover:opacity-100"
                >
                  <Trash2 className="size-4" />
                </button>
              ) : null}
              <span className="w-10 text-right text-xs tabular-nums text-muted">
                {formatDuration(song.duration_ms)}
              </span>
            </span>
          </div>
        );
      })}
      <AddToPlaylistDialog song={addSong} onClose={() => setAddSong(null)} />
    </div>
  );
}
