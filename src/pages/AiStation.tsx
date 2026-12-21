import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  AlertCircle,
  Check,
  Heart,
  ListMusic,
  ListPlus,
  Loader2,
  Music2,
  Pause,
  Play,
  RotateCcw,
  Search,
  SkipForward,
  Sparkles,
  ThumbsDown,
  X,
} from "lucide-react";
import {
  tauri,
  type AiStationSnapshot,
  type FeedbackKind,
  type PlaylistSummary,
  type Song,
  type StationHistoryItem,
  type StationPick,
} from "../api/tauri";
import { AddToPlaylistDialog } from "../components/AddToPlaylistDialog";
import { PageHeader } from "../components/PageHeader";
import { ErrorBox, LoadingRows } from "../components/StateViews";
import { cn, errorText, formatDuration } from "../lib/format";
import { useLikedIds } from "../lib/likes";
import { useAiStationStore } from "../stores/aiStation";
import { useAuthStore } from "../stores/auth";
import { usePlayerStore } from "../stores/player";
import { toast } from "../stores/toast";
import { useUiStore } from "../stores/ui";

function setSnapshot(snapshot: AiStationSnapshot) {
  useAiStationStore.getState().setSnapshot(snapshot);
}

// ----------------------------------------------------------------------
// 入口与状态分流
// ----------------------------------------------------------------------

export function AiStation() {
  const snapshot = useAiStationStore((s) => s.snapshot);
  const loggedIn = Boolean(useAuthStore((s) => s.session?.logged_in));
  const sessionLoaded = useAuthStore((s) => s.session !== null);
  const openLogin = useAuthStore((s) => s.openLogin);
  const setPage = useUiStore((s) => s.setPage);

  useEffect(() => {
    void useAiStationStore.getState().refresh();
  }, []);

  if (!snapshot) {
    return (
      <div className="mx-auto max-w-5xl px-8 py-8">
        <PageHeader title="AI 推歌台" description="边听边学，越听越懂你" />
        <div className="flex items-center justify-center gap-2 rounded-2xl border border-border bg-surface px-6 py-16 text-sm text-muted">
          <Loader2 className="size-4 animate-spin" />
          正在加载…
        </div>
      </div>
    );
  }

  if (!snapshot.configured) {
    return <ConfigureGate onOpenSettings={() => setPage("settings")} />;
  }

  if (!sessionLoaded) {
    return (
      <div className="mx-auto max-w-5xl px-8 py-8">
        <PageHeader title="AI 推歌台" description="边听边学，越听越懂你" />
        <div className="flex items-center justify-center gap-2 rounded-2xl border border-border bg-surface px-6 py-16 text-sm text-muted">
          <Loader2 className="size-4 animate-spin" />
          正在确认登录状态…
        </div>
      </div>
    );
  }

  if (!loggedIn) {
    return <LoginGate onLogin={openLogin} />;
  }

  if (!snapshot.has_seeds) {
    return <InitWizard />;
  }

  if (!snapshot.profile || (snapshot.warming && !snapshot.active)) {
    return <WarmingView snapshot={snapshot} />;
  }

  return <StationView snapshot={snapshot} />;
}

function PageShell({ children }: { children: React.ReactNode }) {
  return (
    <div className="mx-auto max-w-5xl px-8 py-8">
      <PageHeader title="AI 推歌台" description="边听边学，越听越懂你" />
      {children}
    </div>
  );
}

function ConfigureGate({ onOpenSettings }: { onOpenSettings: () => void }) {
  return (
    <PageShell>
      <div className="flex flex-col items-center gap-3 rounded-3xl border border-dashed border-border bg-surface px-6 py-16 text-center">
        <div className="flex size-14 items-center justify-center rounded-2xl bg-gradient-to-br from-violet-500 to-fuchsia-600 text-white shadow-sm">
          <Sparkles className="size-7" />
        </div>
        <div className="text-base font-semibold">先配置 AI 服务</div>
        <p className="max-w-md text-xs leading-relaxed text-muted">
          AI 推歌台需要一个 AI 服务来理解你的音乐口味、挑选歌曲并持续调整推荐。请先在设置中填写服务地址、模型与 API 密钥。
        </p>
        <button
          type="button"
          onClick={onOpenSettings}
          className="mt-1 rounded-full bg-accent px-4 py-1.5 text-xs font-medium text-white transition-colors hover:bg-accent-hover"
        >
          去设置
        </button>
      </div>
    </PageShell>
  );
}

function LoginGate({ onLogin }: { onLogin: () => void }) {
  return (
    <PageShell>
      <div className="flex flex-col items-center gap-3 rounded-2xl border border-dashed border-border bg-surface px-6 py-16 text-center">
        <div className="flex size-14 items-center justify-center rounded-2xl bg-violet-500/12 text-violet-500">
          <Sparkles className="size-7" />
        </div>
        <p className="text-sm text-muted">登录网易云音乐后即可使用 AI 推歌台</p>
        <button
          type="button"
          onClick={onLogin}
          className="rounded-full bg-accent px-4 py-1.5 text-xs font-medium text-white transition-colors hover:bg-accent-hover"
        >
          扫码登录
        </button>
      </div>
    </PageShell>
  );
}

// ----------------------------------------------------------------------
// 初始化向导：选择歌单 / 单独挑歌
// ----------------------------------------------------------------------

function InitWizard() {
  const [selectedPlaylists, setSelectedPlaylists] = useState<Set<number>>(new Set());
  const [selectedSongs, setSelectedSongs] = useState<Map<number, Song>>(new Map());
  const [pickerPlaylist, setPickerPlaylist] = useState<PlaylistSummary | null>(null);
  const [submitting, setSubmitting] = useState(false);

  const playlistsQuery = useQuery({
    queryKey: ["userPlaylists"],
    queryFn: () => tauri.ncmUserPlaylists(),
  });
  const playlists = [...(playlistsQuery.data ?? [])].sort(
    (a, b) => Number(b.special_type === 5) - Number(a.special_type === 5),
  );

  const togglePlaylist = (id: number) => {
    setSelectedPlaylists((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const toggleSong = (song: Song) => {
    setSelectedSongs((prev) => {
      const next = new Map(prev);
      if (next.has(song.id)) next.delete(song.id);
      else next.set(song.id, song);
      return next;
    });
  };

  const addSongs = (songs: Song[]) => {
    setSelectedSongs((prev) => {
      const next = new Map(prev);
      for (const song of songs) next.set(song.id, song);
      return next;
    });
  };

  const removeSongs = (ids: number[]) => {
    setSelectedSongs((prev) => {
      const next = new Map(prev);
      for (const id of ids) next.delete(id);
      return next;
    });
  };

  const canStart = selectedPlaylists.size > 0 || selectedSongs.size > 0;

  const onStart = async () => {
    if (!canStart || submitting) return;
    setSubmitting(true);
    try {
      const snapshot = await tauri.aiStationInitialize(
        [...selectedPlaylists],
        [...selectedSongs.keys()],
      );
      setSnapshot(snapshot);
    } catch (err) {
      toast(`无法开始 AI 推歌：${errorText(err)}`, "error");
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="mx-auto max-w-5xl px-8 py-8">
      <PageHeader title="AI 推歌台" description="先让 AI 认识你的口味，再边听边学" />

      <section className="mb-5 flex items-start gap-3 rounded-2xl border border-border bg-gradient-to-r from-violet-500/10 via-surface to-surface p-5">
        <div className="flex size-10 shrink-0 items-center justify-center rounded-xl bg-violet-500/12 text-violet-500">
          <Sparkles className="size-5" />
        </div>
        <div className="min-w-0">
          <h2 className="text-sm font-semibold">让 AI 先认识你的口味</h2>
          <p className="mt-1 text-xs leading-relaxed text-muted">
            选择几个喜欢的歌单，或从歌单里挑几首歌。AI
            会从中总结你常听的歌手与风格，为你暖启动这一轮推荐；之后你点的每一次喜欢或不喜欢，都会让它越来越懂你。
          </p>
        </div>
      </section>

      <section className="mb-4 rounded-2xl border border-border bg-surface p-5">
        <div className="mb-3 flex flex-wrap items-end justify-between gap-2">
          <div>
            <h2 className="text-sm font-semibold">选择歌单</h2>
            <p className="mt-0.5 text-xs text-muted">
              勾选整个歌单作为口味来源，或点「挑歌」只挑其中几首
            </p>
          </div>
          <span className="text-xs text-muted">已选 {selectedPlaylists.size} 个歌单</span>
        </div>

        {playlistsQuery.isLoading ? (
          <LoadingRows count={5} />
        ) : playlistsQuery.isError ? (
          <ErrorBox
            title="歌单加载失败"
            message={String(playlistsQuery.error)}
            onRetry={() => void playlistsQuery.refetch()}
          />
        ) : playlists.length === 0 ? (
          <div className="rounded-xl border border-dashed border-border px-4 py-8 text-center text-xs text-muted">
            还没有可用的歌单或我喜欢的音乐
          </div>
        ) : (
          <div className="grid max-h-96 gap-2 overflow-y-auto pr-1 sm:grid-cols-2">
            {playlists.map((playlist) => {
              const selected = selectedPlaylists.has(playlist.id);
              return (
                <div
                  key={playlist.id}
                  className={cn(
                    "flex items-center gap-3 rounded-xl border p-2.5 transition-colors",
                    selected
                      ? "border-violet-500/50 bg-violet-500/10"
                      : "border-border bg-surface hover:bg-hover",
                  )}
                >
                  <button
                    type="button"
                    onClick={() => togglePlaylist(playlist.id)}
                    className="flex min-w-0 flex-1 items-center gap-3 text-left"
                  >
                    <div className="size-12 shrink-0 overflow-hidden rounded-lg bg-surface-2">
                      {playlist.cover_url ? (
                        <img src={playlist.cover_url} alt="" className="size-full object-cover" />
                      ) : (
                        <div className="flex size-full items-center justify-center text-muted">
                          <ListMusic className="size-5" />
                        </div>
                      )}
                    </div>
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-sm font-medium">{playlist.name}</div>
                      <div className="truncate text-[11px] text-muted">
                        {playlist.track_count} 首
                      </div>
                    </div>
                    <span
                      className={cn(
                        "flex size-5 shrink-0 items-center justify-center rounded-md border transition-colors",
                        selected
                          ? "border-violet-500 bg-violet-500 text-white"
                          : "border-border bg-surface-2 text-transparent",
                      )}
                    >
                      <Check className="size-3.5" />
                    </span>
                  </button>
                  <button
                    type="button"
                    onClick={() => setPickerPlaylist(playlist)}
                    className="shrink-0 rounded-lg border border-border px-2.5 py-1 text-[11px] transition-colors hover:bg-hover"
                  >
                    挑歌
                  </button>
                </div>
              );
            })}
          </div>
        )}
      </section>

      {selectedSongs.size > 0 ? (
        <section className="mb-4 rounded-2xl border border-border bg-surface p-5">
          <div className="mb-3 flex items-center justify-between gap-2">
            <div>
              <h2 className="text-sm font-semibold">单独挑选的歌曲</h2>
              <p className="mt-0.5 text-xs text-muted">
                这些歌曲会连同所选歌单一起作为初始口味参考
              </p>
            </div>
            <div className="flex shrink-0 items-center gap-2">
              <span className="text-xs text-muted">{selectedSongs.size} 首</span>
              <button
                type="button"
                onClick={() => setSelectedSongs(new Map())}
                className="rounded-lg border border-border px-2.5 py-1 text-[11px] transition-colors hover:bg-hover"
              >
                清空
              </button>
            </div>
          </div>
          <div className="flex max-h-56 flex-col divide-y divide-border/60 overflow-y-auto">
            {[...selectedSongs.values()].map((song) => (
              <div key={song.id} className="flex items-center gap-3 py-2 first:pt-0 last:pb-0">
                <div className="size-9 shrink-0 overflow-hidden rounded-md bg-surface-2">
                  {song.cover_url ? (
                    <img src={song.cover_url} alt="" className="size-full object-cover" />
                  ) : (
                    <div className="flex size-full items-center justify-center text-muted">
                      <Music2 className="size-4" />
                    </div>
                  )}
                </div>
                <div className="min-w-0 flex-1">
                  <div className="truncate text-sm">{song.name}</div>
                  <div className="truncate text-[11px] text-muted">{song.artists}</div>
                </div>
                <button
                  type="button"
                  onClick={() => removeSongs([song.id])}
                  title="移除"
                  aria-label={`移除 ${song.name}`}
                  className="shrink-0 rounded-full p-1 text-muted transition-colors hover:bg-hover hover:text-text"
                >
                  <X className="size-3.5" />
                </button>
              </div>
            ))}
          </div>
        </section>
      ) : null}

      <div className="flex flex-col items-center gap-3 rounded-2xl border border-border bg-surface px-5 py-4 sm:flex-row sm:justify-between">
        <div className="text-center text-xs text-muted sm:text-left">
          已选 <span className="font-medium text-text">{selectedPlaylists.size}</span> 个歌单 ·{" "}
          <span className="font-medium text-text">{selectedSongs.size}</span> 首歌曲
          <div className="mt-0.5 text-[11px]">之后可以在推歌台随时重置这些选择</div>
        </div>
        <button
          type="button"
          onClick={() => void onStart()}
          disabled={submitting || !canStart}
          className="flex shrink-0 items-center gap-1.5 rounded-full bg-accent px-5 py-2 text-xs font-medium text-white transition-colors hover:bg-accent-hover disabled:cursor-not-allowed disabled:opacity-50"
        >
          {submitting ? (
            <Loader2 className="size-3.5 animate-spin" />
          ) : (
            <Sparkles className="size-3.5" />
          )}
          {submitting ? "正在准备…" : "开始 AI 推歌"}
        </button>
      </div>

      {pickerPlaylist ? (
        <SongPickerModal
          playlist={pickerPlaylist}
          selectedSongs={selectedSongs}
          onToggleSong={toggleSong}
          onAddSongs={addSongs}
          onRemoveSongs={removeSongs}
          onClose={() => setPickerPlaylist(null)}
        />
      ) : null}
    </div>
  );
}

function SongPickerModal({
  playlist,
  selectedSongs,
  onToggleSong,
  onAddSongs,
  onRemoveSongs,
  onClose,
}: {
  playlist: PlaylistSummary;
  selectedSongs: Map<number, Song>;
  onToggleSong: (song: Song) => void;
  onAddSongs: (songs: Song[]) => void;
  onRemoveSongs: (ids: number[]) => void;
  onClose: () => void;
}) {
  const [filter, setFilter] = useState("");
  const detail = useQuery({
    queryKey: ["playlist", playlist.id],
    queryFn: () => tauri.ncmPlaylistDetail(playlist.id, 500),
  });
  const tracks = detail.data?.tracks ?? [];
  const keyword = filter.trim().toLowerCase();
  const filtered = keyword
    ? tracks.filter((song) =>
        `${song.name} ${song.artists} ${song.album}`.toLowerCase().includes(keyword),
      )
    : tracks;
  const allSelected = filtered.length > 0 && filtered.every((song) => selectedSongs.has(song.id));
  const selectedCount = tracks.filter((song) => selectedSongs.has(song.id)).length;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4"
      onClick={onClose}
      role="presentation"
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label={`从${playlist.name}挑歌`}
        className="flex max-h-[82vh] w-full max-w-lg flex-col rounded-2xl border border-border bg-surface p-4 shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="mb-3 flex items-start justify-between gap-3">
          <div className="min-w-0">
            <h3 className="truncate text-sm font-semibold">从「{playlist.name}」挑歌</h3>
            <p className="mt-0.5 text-xs text-muted">
              只选其中几首加入初始口味；也可以直接勾选整个歌单
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="关闭"
            className="shrink-0 rounded-full p-1.5 text-muted transition-colors hover:bg-hover hover:text-text"
          >
            <X className="size-4" />
          </button>
        </div>

        <div className="mb-2 flex items-center gap-2">
          <div className="flex min-w-0 flex-1 items-center gap-2 rounded-xl border border-border bg-surface-2 px-3 py-2 focus-within:border-accent">
            <Search className="size-4 shrink-0 text-muted" />
            <input
              type="search"
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              placeholder="筛选歌名、歌手或专辑…"
              className="min-w-0 flex-1 bg-transparent text-xs outline-none placeholder:text-muted"
            />
          </div>
          <button
            type="button"
            disabled={filtered.length === 0}
            onClick={() => {
              if (allSelected) onRemoveSongs(filtered.map((song) => song.id));
              else onAddSongs(filtered);
            }}
            className="shrink-0 rounded-lg border border-border px-2.5 py-1.5 text-[11px] transition-colors hover:bg-hover disabled:opacity-40"
          >
            {allSelected ? "取消全选" : "全选"}
          </button>
        </div>

        <div className="min-h-0 flex-1 overflow-y-auto rounded-xl border border-border">
          {detail.isLoading ? (
            <div className="px-3 py-2">
              <LoadingRows count={8} />
            </div>
          ) : detail.isError ? (
            <div className="p-4">
              <ErrorBox
                title="歌单加载失败"
                message={String(detail.error)}
                onRetry={() => void detail.refetch()}
              />
            </div>
          ) : filtered.length === 0 ? (
            <div className="px-4 py-10 text-center text-xs text-muted">
              {tracks.length === 0 ? "这个歌单里还没有歌曲" : "没有匹配的歌曲"}
            </div>
          ) : (
            <div className="flex flex-col divide-y divide-border/60">
              {filtered.map((song) => {
                const selected = selectedSongs.has(song.id);
                return (
                  <button
                    key={song.id}
                    type="button"
                    onClick={() => onToggleSong(song)}
                    className={cn(
                      "flex items-center gap-3 px-3 py-2 text-left transition-colors hover:bg-hover",
                      selected && "bg-violet-500/10",
                    )}
                  >
                    <span
                      className={cn(
                        "flex size-4 shrink-0 items-center justify-center rounded border transition-colors",
                        selected
                          ? "border-violet-500 bg-violet-500 text-white"
                          : "border-border text-transparent",
                      )}
                    >
                      <Check className="size-3" />
                    </span>
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-xs font-medium">{song.name}</div>
                      <div className="truncate text-[11px] text-muted">
                        {song.artists}
                        {song.album ? ` · ${song.album}` : ""}
                      </div>
                    </div>
                    <span className="shrink-0 text-[11px] text-muted">
                      {formatDuration(song.duration_ms)}
                    </span>
                  </button>
                );
              })}
            </div>
          )}
        </div>

        <div className="mt-3 flex items-center justify-between gap-2">
          <span className="text-[11px] text-muted">此歌单已单独选中 {selectedCount} 首</span>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg bg-accent px-4 py-1.5 text-xs font-medium text-white transition-colors hover:bg-accent-hover"
          >
            完成
          </button>
        </div>
      </div>
    </div>
  );
}

// ----------------------------------------------------------------------
// 暖启动 / 准备中
// ----------------------------------------------------------------------

function WarmingView({ snapshot }: { snapshot: AiStationSnapshot }) {
  const [busy, setBusy] = useState(false);

  const onStart = async () => {
    if (busy) return;
    setBusy(true);
    try {
      setSnapshot(await tauri.aiStationStart());
    } catch (err) {
      toast(`操作失败：${errorText(err)}`, "error");
    } finally {
      setBusy(false);
    }
  };

  const onReset = async () => {
    if (busy) return;
    setBusy(true);
    try {
      setSnapshot(await tauri.aiStationReset());
    } catch (err) {
      toast(`重置失败：${errorText(err)}`, "error");
    } finally {
      setBusy(false);
    }
  };

  const failed = !snapshot.warming && Boolean(snapshot.error);
  const idle = !snapshot.warming && !snapshot.error;

  return (
    <PageShell>
      <div className="flex flex-col items-center gap-4 rounded-3xl border border-border bg-surface px-6 py-16 text-center">
        {snapshot.warming ? (
          <>
            <div className="relative flex size-16 items-center justify-center rounded-2xl bg-gradient-to-br from-violet-500 to-fuchsia-600 text-white shadow-lg">
              <Sparkles className="size-8 animate-pulse" />
            </div>
            <div className="text-base font-semibold">
              {snapshot.warming_text ?? "AI 正在准备你的专属电台…"}
            </div>
            <div className="text-xs text-muted">
              首次使用需要分析你选择的歌曲并挑选推荐，可能需要几十秒
            </div>
          </>
        ) : failed ? (
          <>
            <AlertCircle className="size-8 text-accent" />
            <div className="text-base font-semibold">准备推歌台时出了点问题</div>
            <div className="max-w-lg text-xs leading-relaxed break-all text-muted">
              {snapshot.error}
            </div>
            <div className="mt-1 flex flex-wrap items-center justify-center gap-2">
              <button
                type="button"
                disabled={busy}
                onClick={() => void onStart()}
                className="flex items-center gap-1.5 rounded-full bg-accent px-4 py-1.5 text-xs font-medium text-white transition-colors hover:bg-accent-hover disabled:opacity-60"
              >
                {busy ? <Loader2 className="size-3.5 animate-spin" /> : <RotateCcw className="size-3.5" />}
                重试
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => void onReset()}
                className="rounded-full border border-border px-4 py-1.5 text-xs transition-colors hover:bg-hover disabled:opacity-60"
              >
                重新选择
              </button>
            </div>
          </>
        ) : idle ? (
          <>
            <div className="flex size-16 items-center justify-center rounded-2xl bg-gradient-to-br from-violet-500 to-fuchsia-600 text-white shadow-lg">
              <Sparkles className="size-8" />
            </div>
            <div className="text-base font-semibold">已经记住你的初始选择</div>
            <div className="text-xs text-muted">点击下方按钮，让 AI 开始为你挑歌</div>
            <div className="mt-1 flex flex-wrap items-center justify-center gap-2">
              <button
                type="button"
                disabled={busy}
                onClick={() => void onStart()}
                className="flex items-center gap-1.5 rounded-full bg-accent px-4 py-1.5 text-xs font-medium text-white transition-colors hover:bg-accent-hover disabled:opacity-60"
              >
                {busy ? <Loader2 className="size-3.5 animate-spin" /> : <Play className="size-3.5" fill="currentColor" />}
                开始 AI 推歌
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => void onReset()}
                className="rounded-full border border-border px-4 py-1.5 text-xs transition-colors hover:bg-hover disabled:opacity-60"
              >
                重新选择
              </button>
            </div>
          </>
        ) : null}
      </div>
    </PageShell>
  );
}

// ----------------------------------------------------------------------
// 推歌台主界面
// ----------------------------------------------------------------------

function StationView({ snapshot }: { snapshot: AiStationSnapshot }) {
  const playerState = usePlayerStore((s) => s.state);
  const togglePlay = usePlayerStore((s) => s.togglePlay);
  const queryClient = useQueryClient();
  const likedQuery = useLikedIds();

  const [addSong, setAddSong] = useState<Song | null>(null);
  const [resetOpen, setResetOpen] = useState(false);
  const [resetting, setResetting] = useState(false);
  const [likePending, setLikePending] = useState(false);
  const [dislikePending, setDislikePending] = useState(false);
  const [skipPending, setSkipPending] = useState(false);
  const [continuePending, setContinuePending] = useState(false);

  const current = snapshot.active ? snapshot.current : null;
  const profile = snapshot.profile;
  const history = snapshot.history;
  const likedCount = history.filter((item) => item.feedback === "like").length;
  const dislikedCount = history.filter((item) => item.feedback === "dislike").length;
  const updating = snapshot.updating_profile;
  const fetching = snapshot.fetching;

  const playerTrack = playerState?.track ?? null;
  const isCurrentTrack = Boolean(current && playerTrack && playerTrack.id === current.song.id);
  const isPlaying = isCurrentTrack && playerState?.status === "playing";
  const isBuffering = isCurrentTrack && playerState?.status === "buffering";
  const liked = current
    ? Boolean(likedQuery.data?.includes(current.song.id)) ||
      snapshot.current_feedback === "like"
    : false;

  const onTogglePlay = () => {
    if (!current) return;
    if (isCurrentTrack) void togglePlay();
    else void onContinue();
  };

  const onContinue = async () => {
    if (continuePending) return;
    setContinuePending(true);
    try {
      setSnapshot(await tauri.aiStationStart());
    } catch (err) {
      toast(`操作失败：${errorText(err)}`, "error");
    } finally {
      setContinuePending(false);
    }
  };

  const onLike = async () => {
    if (!current || likePending) return;
    const songId = current.song.id;
    const nextLiked = !liked;
    setLikePending(true);
    try {
      const snapshotNext = await tauri.aiStationLike(songId, nextLiked);
      setSnapshot(snapshotNext);
      queryClient.setQueryData<number[]>(["likedIds"], (old) => {
        if (!old) return old;
        return nextLiked
          ? old.includes(songId)
            ? old
            : [...old, songId]
          : old.filter((id) => id !== songId);
      });
      void queryClient.invalidateQueries({ queryKey: ["likedIds"] });
      void queryClient.invalidateQueries({ queryKey: ["userPlaylists"] });
      void queryClient.invalidateQueries({ queryKey: ["playlist"] });
    } catch (err) {
      toast(`喜欢操作失败：${errorText(err)}`, "error");
    } finally {
      setLikePending(false);
    }
  };

  const onDislike = async () => {
    if (!current || dislikePending) return;
    const songId = current.song.id;
    setDislikePending(true);
    try {
      const snapshotNext = await tauri.aiStationDislike(songId);
      setSnapshot(snapshotNext);
    } catch (err) {
      toast(`操作失败：${errorText(err)}`, "error");
    } finally {
      setDislikePending(false);
    }
  };

  const onSkip = async () => {
    if (skipPending) return;
    setSkipPending(true);
    try {
      setSnapshot(await tauri.aiStationSkip());
    } catch (err) {
      toast(`切歌失败：${errorText(err)}`, "error");
    } finally {
      setSkipPending(false);
    }
  };

  const onReset = async () => {
    if (resetting) return;
    setResetting(true);
    try {
      setSnapshot(await tauri.aiStationReset());
      toast("已重置 AI 推歌偏好", "success");
      setResetOpen(false);
    } catch (err) {
      toast(`重置失败：${errorText(err)}`, "error");
    } finally {
      setResetting(false);
    }
  };

  const transitioning = dislikePending || skipPending;

  return (
    <div className="mx-auto max-w-5xl px-8 py-8">
      <PageHeader title="AI 推歌台" description="边听边学，越听越懂你">
        <button
          type="button"
          onClick={() => setResetOpen(true)}
          className="flex items-center gap-1.5 rounded-full border border-border px-3 py-1.5 text-xs transition-colors hover:bg-hover"
        >
          <RotateCcw className="size-3.5" />
          重置偏好
        </button>
      </PageHeader>

      {snapshot.active && current && snapshot.error ? (
        <div className="mb-4 flex flex-wrap items-center gap-3 rounded-2xl border border-accent/40 bg-accent/10 px-4 py-3 text-xs">
          <AlertCircle className="size-4 shrink-0 text-accent" />
          <span className="min-w-0 flex-1 leading-relaxed break-all text-text">
            {snapshot.error}
          </span>
          <button
            type="button"
            disabled={continuePending}
            onClick={() => void onContinue()}
            className="shrink-0 rounded-full bg-accent px-3 py-1 text-white transition-colors hover:bg-accent-hover disabled:opacity-60"
          >
            {continuePending ? "重试中…" : "重试"}
          </button>
        </div>
      ) : null}

      {current ? (
        <section className="relative mb-6 overflow-hidden rounded-3xl border border-border bg-surface p-6 shadow-sm">
          {current.song.cover_url ? (
            <img
              src={current.song.cover_url}
              alt=""
              aria-hidden="true"
              className="pointer-events-none absolute inset-0 size-full scale-110 object-cover opacity-20 blur-2xl"
            />
          ) : null}
          <div className="pointer-events-none absolute inset-0 bg-gradient-to-r from-surface via-surface/85 to-surface/40" />
          <div className="relative flex flex-col gap-6 sm:flex-row sm:items-center">
            <div className="size-44 shrink-0 overflow-hidden rounded-2xl bg-gradient-to-br from-violet-500/80 to-fuchsia-600 shadow-lg">
              {current.song.cover_url ? (
                <img
                  src={current.song.cover_url}
                  alt={current.song.name}
                  className="size-full object-cover"
                />
              ) : (
                <div className="flex size-full items-center justify-center text-white">
                  <Sparkles className="size-14" />
                </div>
              )}
            </div>
            <div className="min-w-0 flex-1">
              <div className="flex flex-wrap items-center gap-2">
                <span className="inline-flex items-center gap-1 rounded-full bg-violet-500/12 px-2.5 py-0.5 text-[11px] font-medium text-violet-500">
                  <Sparkles className="size-3" />
                  AI 推歌台
                  {isPlaying ? " · 正在播放" : isBuffering ? " · 加载中" : " · 已暂停"}
                </span>
                {snapshot.current_feedback === "like" ? (
                  <span className="inline-flex items-center gap-1 rounded-full bg-accent/10 px-2.5 py-0.5 text-[11px] font-medium text-accent">
                    <Heart className="size-3" fill="currentColor" />
                    已喜欢
                  </span>
                ) : snapshot.current_feedback === "dislike" ? (
                  <span className="inline-flex items-center gap-1 rounded-full bg-surface-2 px-2.5 py-0.5 text-[11px] font-medium text-muted">
                    <ThumbsDown className="size-3" />
                    已标记不喜欢
                  </span>
                ) : null}
              </div>
              <h2 className="mt-2 truncate text-2xl font-bold tracking-tight">
                {current.song.name}
              </h2>
              <p className="mt-1 truncate text-sm text-muted">
                {current.song.artists}
                {current.song.album ? ` · ${current.song.album}` : ""}
              </p>

              <div className="mt-4 flex items-start gap-2 rounded-2xl border border-border/70 bg-surface-2/60 px-3.5 py-2.5 text-xs leading-relaxed">
                <Sparkles className="mt-0.5 size-3.5 shrink-0 text-violet-500" />
                <div className="min-w-0">
                  <span className="font-medium text-text">推荐理由</span>
                  <span className="ml-2 text-muted">
                    {current.reason || "根据你的口味为你挑选"}
                  </span>
                </div>
              </div>

              <div className="mt-5 flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onClick={onTogglePlay}
                  disabled={isBuffering}
                  className="flex items-center gap-1.5 rounded-full bg-accent px-5 py-2 text-xs font-medium text-white transition-colors hover:bg-accent-hover disabled:opacity-70"
                >
                  {isBuffering ? (
                    <Loader2 className="size-3.5 animate-spin" />
                  ) : isPlaying ? (
                    <Pause className="size-3.5" fill="currentColor" />
                  ) : (
                    <Play className="size-3.5" fill="currentColor" />
                  )}
                  {isBuffering ? "加载中" : isPlaying ? "暂停" : isCurrentTrack ? "继续播放" : "播放"}
                </button>
                <button
                  type="button"
                  onClick={() => void onLike()}
                  disabled={likePending}
                  title={liked ? "取消喜欢" : "喜欢这首歌"}
                  className={cn(
                    "flex items-center gap-1.5 rounded-full border border-border px-4 py-2 text-xs transition-colors hover:bg-hover disabled:opacity-50",
                    liked && "border-accent/60 text-accent",
                  )}
                >
                  {likePending ? (
                    <Loader2 className="size-3.5 animate-spin" />
                  ) : (
                    <Heart className="size-3.5" fill={liked ? "currentColor" : "none"} />
                  )}
                  {liked ? "已喜欢" : "喜欢"}
                </button>
                <button
                  type="button"
                  onClick={() => void onDislike()}
                  disabled={dislikePending || skipPending}
                  title="不喜欢（AI 会记住并切到下一首）"
                  className={cn(
                    "flex items-center gap-1.5 rounded-full border border-border px-4 py-2 text-xs transition-colors hover:bg-hover disabled:opacity-50",
                    snapshot.current_feedback === "dislike" && "border-accent/60 text-accent",
                  )}
                >
                  {dislikePending ? (
                    <Loader2 className="size-3.5 animate-spin" />
                  ) : (
                    <ThumbsDown className="size-3.5" />
                  )}
                  不喜欢
                </button>
                <button
                  type="button"
                  onClick={() => void onSkip()}
                  disabled={transitioning}
                  title="跳过这首歌"
                  className="flex items-center gap-1.5 rounded-full border border-border px-4 py-2 text-xs transition-colors hover:bg-hover disabled:opacity-50"
                >
                  {skipPending ? (
                    <Loader2 className="size-3.5 animate-spin" />
                  ) : (
                    <SkipForward className="size-3.5" />
                  )}
                  下一首
                </button>
                <button
                  type="button"
                  onClick={() => setAddSong(current.song)}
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
      ) : snapshot.active ? (
        <section className="mb-6 flex flex-col items-center gap-3 rounded-3xl border border-border bg-surface px-6 py-12 text-center">
          {snapshot.error ? (
            <>
              <AlertCircle className="size-7 text-accent" />
              <div className="text-sm font-semibold">{snapshot.error}</div>
              <button
                type="button"
                disabled={continuePending}
                onClick={() => void onContinue()}
                className="mt-1 flex items-center gap-1.5 rounded-full bg-accent px-4 py-1.5 text-xs font-medium text-white transition-colors hover:bg-accent-hover disabled:opacity-60"
              >
                {continuePending ? (
                  <Loader2 className="size-3.5 animate-spin" />
                ) : (
                  <RotateCcw className="size-3.5" />
                )}
                重试
              </button>
            </>
          ) : (
            <>
              <Loader2 className="size-6 animate-spin text-violet-500" />
              <div className="text-sm text-muted">
                {snapshot.fetching ? "AI 正在为你挑选下一首…" : "正在切换歌曲…"}
              </div>
            </>
          )}
        </section>
      ) : (
        <section className="relative mb-6 overflow-hidden rounded-3xl border border-border bg-surface p-8 text-center shadow-sm">
          <div className="mx-auto mb-4 flex size-16 items-center justify-center rounded-2xl bg-gradient-to-br from-violet-500 to-fuchsia-600 text-white shadow-lg">
            <Sparkles className="size-8" />
          </div>
          <h2 className="text-xl font-bold">
            {snapshot.error ? "推歌台暂时停下了" : "AI 已经记住你的口味"}
          </h2>
          <p className="mx-auto mt-2 max-w-md text-sm leading-relaxed break-all text-muted">
            {snapshot.error
              ? snapshot.error
              : history.length > 0
                ? `上次听了 ${history.length} 首，喜欢 ${likedCount} 首、不喜欢 ${dislikedCount} 首。继续后 AI 会接着为你挑选。`
                : "继续后 AI 会结合你的初始口味，为你挑选第一批歌曲。"}
          </p>
          <div className="mt-5 flex flex-wrap items-center justify-center gap-2">
            <button
              type="button"
              onClick={() => void onContinue()}
              disabled={continuePending || snapshot.warming || snapshot.fetching}
              className="flex items-center gap-1.5 rounded-full bg-accent px-5 py-2 text-xs font-medium text-white transition-colors hover:bg-accent-hover disabled:opacity-60"
            >
              {continuePending ? (
                <Loader2 className="size-3.5 animate-spin" />
              ) : (
                <Play className="size-3.5" fill="currentColor" />
              )}
              {snapshot.error ? "重试" : "继续 AI 推歌"}
            </button>
          </div>
        </section>
      )}

      <div className="grid gap-4 lg:grid-cols-5">
        <section className="rounded-2xl border border-border bg-surface p-5 lg:col-span-2">
          <div className="mb-3 flex items-center justify-between gap-2">
            <h2 className="flex items-center gap-2 text-sm font-semibold">
              <Sparkles className="size-4 text-violet-500" />
              本轮偏好
            </h2>
            {updating ? (
              <span className="flex shrink-0 items-center gap-1 text-[11px] text-violet-500">
                <Loader2 className="size-3 animate-spin" />
                AI 正在更新…
              </span>
            ) : null}
          </div>
          {profile ? (
            <div className="flex flex-col gap-3 text-xs">
              {profile.summary ? (
                <p className="leading-relaxed text-text">{profile.summary}</p>
              ) : null}
              <ChipGroup label="喜欢的歌手" items={profile.favorite_artists} />
              <ChipGroup label="风格关键词" items={profile.keywords} />
              <ChipGroup label="尽量避开" items={profile.avoid} tone="muted" />
              {!profile.summary &&
              profile.favorite_artists.length === 0 &&
              profile.keywords.length === 0 &&
              profile.avoid.length === 0 ? (
                <div className="text-muted">AI 正在形成这轮偏好…</div>
              ) : null}
            </div>
          ) : (
            <div className="text-xs text-muted">AI 正在了解你的口味…</div>
          )}
          {updating ? (
            <div className="mt-3 text-[11px] leading-relaxed text-muted">
              AI 正在根据你的喜欢 / 不喜欢调整这一轮的推荐。
            </div>
          ) : null}
          <div className="mt-4 flex flex-wrap gap-x-4 gap-y-1 border-t border-border/60 pt-3 text-[11px] text-muted">
            <span>已播放 {history.length} 首</span>
            <span>喜欢 {likedCount}</span>
            <span>不喜欢 {dislikedCount}</span>
            <span>
              初始来源：{snapshot.seed_playlists.length} 个歌单 · {snapshot.seed_songs.length}{" "}
              首歌曲
            </span>
          </div>
        </section>

        <section className="rounded-2xl border border-border bg-surface p-5 lg:col-span-3">
          <div className="mb-3 flex items-center justify-between gap-2">
            <h2 className="flex items-center gap-2 text-sm font-semibold">
              <ListMusic className="size-4 text-violet-500" />
              接下来
            </h2>
            <span className="text-[11px] text-muted">
              {fetching
                ? "AI 正在挑选下一首…"
                : snapshot.queue.length > 0
                  ? `${snapshot.queue.length} 首待播`
                  : ""}
            </span>
          </div>
          {snapshot.queue.length > 0 ? (
            <div className="flex flex-col divide-y divide-border/60">
              {snapshot.queue.map((pick) => (
                <PickRow key={pick.song.id} pick={pick} />
              ))}
            </div>
          ) : fetching ? (
            <LoadingRows count={3} />
          ) : (
            <div className="rounded-xl border border-dashed border-border px-4 py-8 text-center text-xs text-muted">
              {snapshot.active ? "AI 会持续为你补充下一首" : "继续播放后，AI 会为你挑选接下来的歌曲"}
            </div>
          )}
        </section>
      </div>

      <section className="mt-4 rounded-2xl border border-border bg-surface p-5">
        <div className="mb-3 flex items-center justify-between gap-2">
          <h2 className="flex items-center gap-2 text-sm font-semibold">
            <Heart className="size-4 text-accent" />
            已播放
          </h2>
          <span className="text-[11px] text-muted">{history.length} 首</span>
        </div>
        {history.length > 0 ? (
          <div className="flex max-h-96 flex-col divide-y divide-border/60 overflow-y-auto">
            {[...history].reverse().map((item, index) => (
              <HistoryRow
                key={`${item.song.id}-${item.played_at}-${index}`}
                item={item}
                isCurrent={Boolean(current && item.song.id === current.song.id)}
                active={snapshot.active}
              />
            ))}
          </div>
        ) : (
          <div className="rounded-xl border border-dashed border-border px-4 py-8 text-center text-xs text-muted">
            还没有播放记录。喜欢或不喜欢一首歌，都会记在这里。
          </div>
        )}
      </section>

      <AddToPlaylistDialog song={addSong} onClose={() => setAddSong(null)} />

      {resetOpen ? (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4"
          onClick={() => {
            if (!resetting) setResetOpen(false);
          }}
          role="presentation"
        >
          <div
            role="dialog"
            aria-modal="true"
            aria-label="重置 AI 偏好"
            className="w-full max-w-sm rounded-2xl border border-border bg-surface p-4 shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <h3 className="text-sm font-semibold">重置 AI 偏好？</h3>
            <p className="mt-2 text-xs leading-relaxed text-muted">
              将清空你选择的歌单与歌曲、本轮 AI 偏好、喜欢 / 不喜欢记录和待播队列，并停止推歌台播放。此操作无法撤销。
            </p>
            <div className="mt-4 flex justify-end gap-2">
              <button
                type="button"
                disabled={resetting}
                onClick={() => setResetOpen(false)}
                className="rounded-lg border border-border px-3 py-1.5 text-xs transition-colors hover:bg-hover disabled:opacity-50"
              >
                取消
              </button>
              <button
                type="button"
                disabled={resetting}
                onClick={() => void onReset()}
                className="flex items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 text-xs font-medium text-white transition-colors hover:bg-accent-hover disabled:opacity-60"
              >
                {resetting ? <Loader2 className="size-3.5 animate-spin" /> : null}
                {resetting ? "重置中…" : "确认重置"}
              </button>
            </div>
          </div>
        </div>
      ) : null}
    </div>
  );
}

function ChipGroup({
  label,
  items,
  tone,
}: {
  label: string;
  items: string[];
  tone?: "muted";
}) {
  if (items.length === 0) return null;
  return (
    <div>
      <div className="mb-1.5 text-[11px] text-muted">{label}</div>
      <div className="flex flex-wrap gap-1.5">
        {items.map((item) => (
          <span
            key={item}
            className={cn(
              "rounded-full border px-2.5 py-0.5 text-[11px]",
              tone === "muted"
                ? "border-border bg-surface-2 text-muted line-through"
                : "border-border bg-surface-2 text-text",
            )}
          >
            {item}
          </span>
        ))}
      </div>
    </div>
  );
}

function PickRow({ pick }: { pick: StationPick }) {
  return (
    <div className="flex items-center gap-3 py-2.5 first:pt-0 last:pb-0">
      <div className="size-10 shrink-0 overflow-hidden rounded-lg bg-surface-2">
        {pick.song.cover_url ? (
          <img src={pick.song.cover_url} alt="" className="size-full object-cover" />
        ) : (
          <div className="flex size-full items-center justify-center text-muted">
            <Music2 className="size-4" />
          </div>
        )}
      </div>
      <div className="min-w-0 flex-1">
        <div className="truncate text-sm font-medium">{pick.song.name}</div>
        <div className="truncate text-xs text-muted">{pick.song.artists}</div>
        {pick.reason ? (
          <div className="mt-0.5 flex items-center gap-1 text-[11px] text-muted">
            <Sparkles className="size-3 shrink-0 text-violet-500" />
            <span className="truncate">{pick.reason}</span>
          </div>
        ) : null}
      </div>
      <span className="shrink-0 text-[11px] text-muted">
        {formatDuration(pick.song.duration_ms)}
      </span>
    </div>
  );
}

function HistoryRow({
  item,
  isCurrent,
  active,
}: {
  item: StationHistoryItem;
  isCurrent: boolean;
  active: boolean;
}) {
  return (
    <div className="flex items-center gap-3 py-2.5 first:pt-0 last:pb-0">
      <div className="size-9 shrink-0 overflow-hidden rounded-lg bg-surface-2">
        {item.song.cover_url ? (
          <img src={item.song.cover_url} alt="" className="size-full object-cover" />
        ) : (
          <div className="flex size-full items-center justify-center text-muted">
            <Music2 className="size-4" />
          </div>
        )}
      </div>
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-1.5">
          {active && isCurrent ? (
            <Music2 className="size-3.5 shrink-0 text-accent" aria-label="正在播放" />
          ) : null}
          <span className={cn("truncate text-sm", isCurrent && active && "font-medium")}>
            {item.song.name}
          </span>
        </div>
        <div className="truncate text-[11px] text-muted">{item.song.artists}</div>
        {item.reason ? (
          <div className="mt-0.5 flex items-center gap-1 text-[11px] text-muted">
            <Sparkles className="size-3 shrink-0 text-violet-500" />
            <span className="truncate">{item.reason}</span>
          </div>
        ) : null}
      </div>
      <FeedbackBadge feedback={item.feedback} playing={active && isCurrent} />
    </div>
  );
}

function FeedbackBadge({
  feedback,
  playing,
}: {
  feedback: FeedbackKind | null;
  playing: boolean;
}) {
  if (feedback === "like") {
    return (
      <span className="flex shrink-0 items-center gap-1 rounded-full bg-accent/10 px-2 py-0.5 text-[11px] text-accent">
        <Heart className="size-3" fill="currentColor" />
        喜欢
      </span>
    );
  }
  if (feedback === "dislike") {
    return (
      <span className="flex shrink-0 items-center gap-1 rounded-full bg-surface-2 px-2 py-0.5 text-[11px] text-muted">
        <ThumbsDown className="size-3" />
        不喜欢
      </span>
    );
  }
  if (feedback === "skip") {
    return (
      <span className="flex shrink-0 items-center gap-1 rounded-full bg-surface-2 px-2 py-0.5 text-[11px] text-muted">
        <SkipForward className="size-3" />
        跳过
      </span>
    );
  }
  if (feedback === "unavailable") {
    return (
      <span className="flex shrink-0 items-center gap-1 rounded-full bg-surface-2 px-2 py-0.5 text-[11px] text-muted">
        <AlertCircle className="size-3" />
        无法播放
      </span>
    );
  }
  return (
    <span
      className={cn(
        "shrink-0 rounded-full px-2 py-0.5 text-[11px]",
        playing ? "bg-accent/10 text-accent" : "bg-surface-2 text-muted",
      )}
    >
      {playing ? "正在播放" : "已播放"}
    </span>
  );
}
