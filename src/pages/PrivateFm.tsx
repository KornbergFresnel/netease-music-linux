import { useCallback, useEffect, useRef, useState } from "react";
import { useMutation } from "@tanstack/react-query";
import {
  Heart,
  ListPlus,
  Loader2,
  Pause,
  Play,
  Radio,
  RefreshCw,
  SkipForward,
  ThumbsDown,
} from "lucide-react";
import { tauri, type Song } from "../api/tauri";
import { AddToPlaylistDialog } from "../components/AddToPlaylistDialog";
import { PageHeader } from "../components/PageHeader";
import { ErrorBox } from "../components/StateViews";
import { SongTable } from "../components/SongTable";
import { cn, errorText } from "../lib/format";
import { useLikedIds, useLikeSong } from "../lib/likes";
import { playSongs } from "../lib/play";
import { useAuthStore } from "../stores/auth";
import { usePlayerStore } from "../stores/player";
import { toast } from "../stores/toast";

export function PrivateFm() {
  const loggedIn = Boolean(useAuthStore((s) => s.session?.logged_in));
  const openLogin = useAuthStore((s) => s.openLogin);

  const playerState = usePlayerStore((s) => s.state);
  const togglePlay = usePlayerStore((s) => s.togglePlay);

  const [songs, setSongs] = useState<Song[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [started, setStarted] = useState(false);
  const [addSong, setAddSong] = useState<Song | null>(null);
  const requestSeq = useRef(0);
  const fetchedRef = useRef(false);

  const likedQuery = useLikedIds();
  const likeMutation = useLikeSong();
  const trashMutation = useMutation({
    mutationFn: (songId: number) => tauri.ncmFmTrash(songId),
  });

  const loadBatch = useCallback(async (autoPlay: boolean, excludeId?: number) => {
    const seq = ++requestSeq.current;
    setLoading(true);
    setError(null);
    try {
      const list = await tauri.ncmPersonalFm();
      if (seq !== requestSeq.current) return;
      const filtered =
        excludeId != null ? list.filter((song) => song.id !== excludeId) : list;
      const next = filtered.length > 0 ? filtered : list;
      if (next.length === 0) {
        setSongs([]);
        setError("私人 FM 暂未返回歌曲，请稍后重试");
        return;
      }
      setSongs(next);
      if (autoPlay) {
        setStarted(true);
        await playSongs(next, 0);
      }
    } catch (err) {
      if (seq !== requestSeq.current) return;
      const message = errorText(err);
      setError(message);
      toast(`私人 FM 加载失败：${message}`, "error");
    } finally {
      if (seq === requestSeq.current) setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (!loggedIn) {
      fetchedRef.current = false;
      requestSeq.current += 1;
      setSongs([]);
      setError(null);
      setStarted(false);
      setLoading(false);
      return;
    }
    if (fetchedRef.current) return;
    fetchedRef.current = true;
    void loadBatch(false);
  }, [loggedIn, loadBatch]);

  const track = playerState?.track ?? null;
  const isFmPlaying = Boolean(track && songs.some((song) => song.id === track.id));
  const isPlaying = playerState?.status === "playing";
  const isBuffering = playerState?.status === "buffering";
  const currentFmSong =
    (track && songs.find((song) => song.id === track.id)) || songs[0] || null;

  // 队列播放完当前 FM 批次后自动获取下一批，保持 FM 连续播放
  useEffect(() => {
    if (!started || loading || !loggedIn || songs.length === 0) return;
    const st = playerState;
    if (!st || st.status !== "stopped" || !st.track) return;
    if (!songs.some((song) => song.id === st.track!.id)) return;
    if (st.current_index != null && st.current_index < st.queue.length - 1) return;
    void loadBatch(true);
  }, [playerState, started, loading, loggedIn, songs, loadBatch]);

  const onMainControl = () => {
    if (isFmPlaying) {
      void togglePlay();
    } else if (songs.length > 0) {
      setStarted(true);
      void playSongs(songs, 0).catch((err) => toast(`播放失败：${errorText(err)}`, "error"));
    } else {
      void loadBatch(true);
    }
  };

  const liked = currentFmSong ? (likedQuery.data ?? []).includes(currentFmSong.id) : false;
  const likePending =
    likeMutation.isPending &&
    currentFmSong != null &&
    likeMutation.variables?.trackId === currentFmSong.id;

  const onLike = () => {
    if (!currentFmSong) return;
    likeMutation.mutate({ trackId: currentFmSong.id, like: !liked });
  };

  const onTrash = async () => {
    if (!currentFmSong || trashMutation.isPending) return;
    const target = currentFmSong;
    try {
      await trashMutation.mutateAsync(target.id);
      toast("已标记不感兴趣，将为你减少类似推荐", "success");
      setSongs((prev) => prev.filter((song) => song.id !== target.id));
      await loadBatch(true, target.id);
    } catch (err) {
      toast(`操作失败：${errorText(err)}`, "error");
    }
  };

  const onNext = () => {
    void loadBatch(true, currentFmSong?.id ?? track?.id);
  };

  if (!loggedIn) {
    return (
      <div className="mx-auto max-w-5xl px-8 py-8">
        <PageHeader title="私人 FM" description="无限播放，只为你推荐" />
        <div className="flex flex-col items-center gap-3 rounded-2xl border border-dashed border-border bg-surface px-6 py-16 text-center">
          <div className="flex size-14 items-center justify-center rounded-2xl bg-sky-500/12 text-sky-500">
            <Radio className="size-7" />
          </div>
          <p className="text-sm text-muted">登录网易云音乐后即可收听私人 FM</p>
          <button
            type="button"
            onClick={openLogin}
            className="rounded-full bg-accent px-4 py-1.5 text-xs font-medium text-white transition-colors hover:bg-accent-hover"
          >
            扫码登录
          </button>
        </div>
      </div>
    );
  }

  return (
    <div className="mx-auto max-w-5xl px-8 py-8">
      <PageHeader title="私人 FM" description="无限播放，只为你推荐">
        <button
          type="button"
          onClick={() => void loadBatch(false)}
          disabled={loading}
          title="重新获取一批 FM 推荐"
          className="flex items-center gap-1.5 rounded-full border border-border px-3 py-1.5 text-xs transition-colors hover:bg-hover disabled:opacity-50"
        >
          <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
          换一批
        </button>
      </PageHeader>

      {error && songs.length === 0 ? (
        <ErrorBox
          title="私人 FM 加载失败"
          message={error}
          onRetry={() => void loadBatch(false)}
        />
      ) : currentFmSong ? (
        <section className="relative mb-6 overflow-hidden rounded-3xl border border-border bg-surface p-6 shadow-sm">
          {currentFmSong.cover_url ? (
            <img
              src={currentFmSong.cover_url}
              alt=""
              aria-hidden="true"
              className="pointer-events-none absolute inset-0 size-full scale-110 object-cover opacity-20 blur-2xl"
            />
          ) : null}
          <div className="pointer-events-none absolute inset-0 bg-gradient-to-r from-surface via-surface/85 to-surface/40" />
          <div className="relative flex flex-col gap-6 sm:flex-row sm:items-center">
            <div className="size-44 shrink-0 overflow-hidden rounded-2xl bg-gradient-to-br from-sky-500/80 to-indigo-700 shadow-lg">
              {currentFmSong.cover_url ? (
                <img
                  src={currentFmSong.cover_url}
                  alt={currentFmSong.name}
                  className="size-full object-cover"
                />
              ) : (
                <div className="flex size-full items-center justify-center text-white">
                  <Radio className="size-14" />
                </div>
              )}
            </div>
            <div className="min-w-0 flex-1">
              <span className="inline-flex items-center gap-1 rounded-full bg-sky-500/15 px-2.5 py-0.5 text-[11px] font-medium text-sky-500">
                <Radio className="size-3" />
                私人 FM
                {isFmPlaying && isPlaying ? " · 正在播放" : ""}
              </span>
              <h2 className="mt-2 truncate text-2xl font-bold tracking-tight">
                {currentFmSong.name}
              </h2>
              <p className="mt-1 truncate text-sm text-muted">
                {currentFmSong.artists}
                {currentFmSong.album ? ` · ${currentFmSong.album}` : ""}
              </p>

              <div className="mt-5 flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onClick={onMainControl}
                  disabled={isFmPlaying && isBuffering}
                  className="flex items-center gap-1.5 rounded-full bg-accent px-5 py-2 text-xs font-medium text-white transition-colors hover:bg-accent-hover disabled:opacity-70"
                >
                  {isFmPlaying && isBuffering ? (
                    <Loader2 className="size-3.5 animate-spin" />
                  ) : isFmPlaying && isPlaying ? (
                    <Pause className="size-3.5" fill="currentColor" />
                  ) : (
                    <Play className="size-3.5" fill="currentColor" />
                  )}
                  {isFmPlaying && isPlaying ? "暂停" : isFmPlaying ? "继续播放" : "播放 FM"}
                </button>
                <button
                  type="button"
                  onClick={onLike}
                  disabled={likePending}
                  title={liked ? "取消喜欢" : "喜欢"}
                  className={cn(
                    "flex items-center gap-1.5 rounded-full border border-border px-4 py-2 text-xs transition-colors hover:bg-hover disabled:opacity-50",
                    liked && "border-accent/60 text-accent",
                  )}
                >
                  <Heart className="size-3.5" fill={liked ? "currentColor" : "none"} />
                  {liked ? "已喜欢" : "喜欢"}
                </button>
                <button
                  type="button"
                  onClick={() => void onTrash()}
                  disabled={trashMutation.isPending}
                  title="不感兴趣（减少类似推荐并切歌）"
                  className="flex items-center gap-1.5 rounded-full border border-border px-4 py-2 text-xs transition-colors hover:bg-hover disabled:opacity-50"
                >
                  {trashMutation.isPending ? (
                    <Loader2 className="size-3.5 animate-spin" />
                  ) : (
                    <ThumbsDown className="size-3.5" />
                  )}
                  不感兴趣
                </button>
                <button
                  type="button"
                  onClick={onNext}
                  disabled={loading}
                  title="切到下一批 FM 推荐"
                  className="flex items-center gap-1.5 rounded-full border border-border px-4 py-2 text-xs transition-colors hover:bg-hover disabled:opacity-50"
                >
                  {loading ? (
                    <Loader2 className="size-3.5 animate-spin" />
                  ) : (
                    <SkipForward className="size-3.5" />
                  )}
                  下一首
                </button>
                <button
                  type="button"
                  onClick={() => setAddSong(currentFmSong)}
                  title="添加到歌单"
                  className="flex items-center gap-1.5 rounded-full border border-border px-4 py-2 text-xs transition-colors hover:bg-hover"
                >
                  <ListPlus className="size-3.5" />
                  添加到歌单
                </button>
              </div>
            </div>
          </div>
        </section>
      ) : loading ? (
        <div className="flex items-center justify-center gap-2 rounded-2xl border border-border bg-surface px-6 py-16 text-sm text-muted">
          <Loader2 className="size-4 animate-spin" />
          正在获取私人 FM 推荐…
        </div>
      ) : (
        <div className="rounded-2xl border border-dashed border-border bg-surface px-6 py-12 text-center text-sm text-muted">
          暂无推荐，点击「换一批」重试
        </div>
      )}

      {songs.length > 0 ? (
        <>
          <div className="mb-2 flex items-center justify-between px-1 text-xs text-muted">
            <span>本次 FM 推荐 · {songs.length} 首</span>
            {loading ? <span>正在获取下一批…</span> : null}
          </div>
          <div className="rounded-2xl border border-border bg-surface px-3 py-2">
            <SongTable
              songs={songs}
              showCover
              onPlay={(index) => {
                setStarted(true);
                void playSongs(songs, index).catch((err) =>
                  toast(`播放失败：${errorText(err)}`, "error"),
                );
              }}
            />
          </div>
        </>
      ) : null}

      <AddToPlaylistDialog song={addSong} onClose={() => setAddSong(null)} />
    </div>
  );
}
