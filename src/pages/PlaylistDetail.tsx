import { useState, type FormEvent, type ReactNode } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ArrowLeft,
  ListMusic,
  Loader2,
  Pencil,
  Play,
  Plus,
  Shuffle,
  Trash2,
  X,
} from "lucide-react";
import { tauri, type Song } from "../api/tauri";
import { PageHeader } from "../components/PageHeader";
import { PlaylistCard } from "../components/PlaylistCard";
import { SongTable } from "../components/SongTable";
import { ErrorBox, LoadingRows } from "../components/StateViews";
import { errorText, formatCount } from "../lib/format";
import { playSongs } from "../lib/play";
import { useAuthStore } from "../stores/auth";
import { toast } from "../stores/toast";
import { useUiStore } from "../stores/ui";

function GridSkeleton() {
  return (
    <div className="grid grid-cols-2 gap-4 sm:grid-cols-3 lg:grid-cols-5">
      {Array.from({ length: 5 }, (_, i) => (
        <div key={i} className="flex flex-col gap-2">
          <div className="aspect-square w-full animate-pulse rounded-xl bg-surface-2" />
          <div className="h-3 w-2/3 animate-pulse rounded-full bg-surface-2" />
        </div>
      ))}
    </div>
  );
}

function Modal({
  title,
  onClose,
  children,
}: {
  title: string;
  onClose: () => void;
  children: ReactNode;
}) {
  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4"
      onClick={onClose}
      role="presentation"
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className="w-full max-w-md rounded-2xl border border-border bg-surface p-5 shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="mb-4 flex items-center justify-between gap-3">
          <h2 className="text-sm font-semibold">{title}</h2>
          <button
            type="button"
            aria-label="关闭"
            onClick={onClose}
            className="rounded-full p-1 text-muted transition-colors hover:bg-hover hover:text-text"
          >
            <X className="size-4" />
          </button>
        </div>
        {children}
      </div>
    </div>
  );
}

/** 「歌单」页：未选中具体歌单时展示我的歌单列表 */
function MyPlaylists() {
  const queryClient = useQueryClient();
  const loggedIn = Boolean(useAuthStore((s) => s.session?.logged_in));
  const openLogin = useAuthStore((s) => s.openLogin);
  const openPlaylist = useUiStore((s) => s.openPlaylist);

  const [createOpen, setCreateOpen] = useState(false);
  const [name, setName] = useState("");
  const [privacy, setPrivacy] = useState(false);

  const query = useQuery({
    queryKey: ["userPlaylists"],
    queryFn: () => tauri.ncmUserPlaylists(),
    enabled: loggedIn,
  });

  const createMutation = useMutation({
    mutationFn: ({ name, privacy }: { name: string; privacy: number }) =>
      tauri.ncmPlaylistCreate(name, privacy),
    onSuccess: (playlist) => {
      toast(`已创建歌单「${playlist.name}」`, "success");
      void queryClient.invalidateQueries({ queryKey: ["userPlaylists"] });
      setCreateOpen(false);
      setName("");
      setPrivacy(false);
    },
    onError: (err) => toast(`创建歌单失败：${errorText(err)}`, "error"),
  });

  const openCreate = () => {
    setName("");
    setPrivacy(false);
    setCreateOpen(true);
  };

  const onCreate = (event: FormEvent) => {
    event.preventDefault();
    const trimmed = name.trim();
    if (!trimmed) {
      toast("请输入歌单名称", "error");
      return;
    }
    createMutation.mutate({ name: trimmed, privacy: privacy ? 10 : 0 });
  };

  return (
    <div className="mx-auto max-w-5xl px-8 py-8">
      <PageHeader title="我的歌单" description="你创建和收藏的歌单（含「我喜欢的音乐」）">
        {loggedIn ? (
          <button
            type="button"
            onClick={openCreate}
            className="flex items-center gap-1.5 rounded-full bg-accent px-4 py-2 text-xs font-medium text-white transition-colors hover:bg-accent-hover"
          >
            <Plus className="size-3.5" />
            新建歌单
          </button>
        ) : null}
      </PageHeader>

      {!loggedIn ? (
        <div className="flex flex-col items-center gap-3 rounded-2xl border border-dashed border-border bg-surface px-6 py-16 text-center">
          <ListMusic className="size-8 text-muted" />
          <p className="text-sm text-muted">登录后即可查看你的歌单</p>
          <button
            type="button"
            onClick={openLogin}
            className="rounded-full bg-accent px-4 py-1.5 text-xs font-medium text-white transition-colors hover:bg-accent-hover"
          >
            扫码登录
          </button>
        </div>
      ) : query.isLoading ? (
        <GridSkeleton />
      ) : query.isError ? (
        <ErrorBox
          title="歌单加载失败"
          message={String(query.error)}
          onRetry={() => void query.refetch()}
        />
      ) : (query.data ?? []).length === 0 ? (
        <div className="rounded-2xl border border-dashed border-border bg-surface px-6 py-16 text-center text-sm text-muted">
          暂无歌单
        </div>
      ) : (
        <div className="grid grid-cols-2 gap-4 sm:grid-cols-3 lg:grid-cols-5">
          {(query.data ?? []).map((playlist) => (
            <PlaylistCard
              key={playlist.id}
              coverUrl={playlist.cover_url}
              name={playlist.name}
              subtitle={`${playlist.track_count} 首`}
              badge={playlist.special_type === 5 ? "红心" : undefined}
              onClick={() => openPlaylist(playlist.id)}
            />
          ))}
        </div>
      )}

      {createOpen ? (
        <Modal title="新建歌单" onClose={() => setCreateOpen(false)}>
          <form onSubmit={onCreate} className="flex flex-col gap-3">
            <label className="flex flex-col gap-1.5 text-xs text-muted">
              歌单名称
              <input
                autoFocus
                value={name}
                maxLength={40}
                onChange={(e) => setName(e.target.value)}
                placeholder="给歌单起个名字（最多 40 个字符）"
                className="rounded-xl border border-border bg-bg px-3 py-2 text-sm text-text outline-none focus:border-accent"
              />
            </label>
            <label className="flex items-center gap-2 text-xs text-muted">
              <input
                type="checkbox"
                checked={privacy}
                onChange={(e) => setPrivacy(e.target.checked)}
                className="size-3.5 accent-[var(--color-accent)]"
              />
              设为私密歌单（仅自己可见）
            </label>
            <div className="mt-1 flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setCreateOpen(false)}
                className="rounded-full border border-border px-4 py-2 text-xs transition-colors hover:bg-hover"
              >
                取消
              </button>
              <button
                type="submit"
                disabled={createMutation.isPending}
                className="flex items-center gap-1.5 rounded-full bg-accent px-4 py-2 text-xs font-medium text-white transition-colors hover:bg-accent-hover disabled:opacity-60"
              >
                {createMutation.isPending ? <Loader2 className="size-3.5 animate-spin" /> : null}
                创建
              </button>
            </div>
          </form>
        </Modal>
      ) : null}
    </div>
  );
}

/** 歌单 / 榜单详情 */
function PlaylistView({ id }: { id: number }) {
  const queryClient = useQueryClient();
  const goToPlaylists = useUiStore((s) => s.goToPlaylists);
  const userId = useAuthStore((s) => s.session?.user?.user_id ?? null);

  const [editOpen, setEditOpen] = useState(false);
  const [editName, setEditName] = useState("");
  const [editDesc, setEditDesc] = useState("");
  const [deleteOpen, setDeleteOpen] = useState(false);

  const query = useQuery({
    queryKey: ["playlist", id],
    queryFn: () => tauri.ncmPlaylistDetail(id),
    staleTime: 5 * 60_000,
  });

  const detail = query.data;
  const editable = Boolean(
    detail &&
      userId != null &&
      detail.playlist.creator_id === userId &&
      detail.playlist.special_type !== 5,
  );

  const updateMutation = useMutation({
    mutationFn: (patch: { name: string; desc: string }) => tauri.ncmPlaylistUpdate(id, patch),
    onSuccess: () => {
      toast("歌单信息已更新", "success");
      void queryClient.invalidateQueries({ queryKey: ["playlist", id] });
      void queryClient.invalidateQueries({ queryKey: ["userPlaylists"] });
      setEditOpen(false);
    },
    onError: (err) => toast(`更新歌单失败：${errorText(err)}`, "error"),
  });

  const deleteMutation = useMutation({
    mutationFn: () => tauri.ncmPlaylistDelete(id),
    onSuccess: () => {
      toast(`已删除歌单「${detail?.playlist.name ?? ""}」`, "success");
      void queryClient.invalidateQueries({ queryKey: ["userPlaylists"] });
      queryClient.removeQueries({ queryKey: ["playlist", id] });
      setDeleteOpen(false);
      goToPlaylists();
    },
    onError: (err) => toast(`删除歌单失败：${errorText(err)}`, "error"),
  });

  const removeMutation = useMutation({
    mutationFn: (trackIds: number[]) => tauri.ncmPlaylistRemoveTracks(id, trackIds),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["playlist", id] });
      void queryClient.invalidateQueries({ queryKey: ["userPlaylists"] });
    },
    onError: (err) => toast(`移除歌曲失败：${errorText(err)}`, "error"),
  });

  const onPlayAll = () => {
    if (detail && detail.tracks.length > 0) void playSongs(detail.tracks, 0);
  };
  const onShufflePlay = () => {
    if (detail && detail.tracks.length > 0) {
      const start = Math.floor(Math.random() * detail.tracks.length);
      void playSongs(detail.tracks, start);
    }
  };

  const openEdit = () => {
    if (!detail) return;
    setEditName(detail.playlist.name);
    setEditDesc(detail.playlist.description);
    setEditOpen(true);
  };

  const onEditSubmit = (event: FormEvent) => {
    event.preventDefault();
    const trimmed = editName.trim();
    if (!trimmed) {
      toast("歌单名称不能为空", "error");
      return;
    }
    updateMutation.mutate({ name: trimmed, desc: editDesc.trim() });
  };

  const onRemoveTrack = (song: Song) => {
    removeMutation.mutate([song.id], {
      onSuccess: () => toast(`已从歌单移除「${song.name}」`, "success"),
    });
  };

  return (
    <div className="mx-auto max-w-5xl px-8 py-8">
      <button
        type="button"
        onClick={goToPlaylists}
        className="mb-4 flex items-center gap-1 text-xs text-muted transition-colors hover:text-text"
      >
        <ArrowLeft className="size-3.5" />
        返回我的歌单
      </button>

      {query.isLoading ? (
        <>
          <section className="mb-6 flex items-center gap-5">
            <div className="size-40 shrink-0 animate-pulse rounded-2xl bg-surface-2" />
            <div className="flex flex-1 flex-col gap-2">
              <div className="h-4 w-16 animate-pulse rounded-full bg-surface-2" />
              <div className="h-6 w-1/2 animate-pulse rounded-full bg-surface-2" />
              <div className="h-3 w-1/3 animate-pulse rounded-full bg-surface-2" />
            </div>
          </section>
          <div className="rounded-2xl border border-border bg-surface px-3 py-3">
            <LoadingRows count={10} />
          </div>
        </>
      ) : query.isError ? (
        <ErrorBox
          title="歌单加载失败"
          message={String(query.error)}
          onRetry={() => void query.refetch()}
        />
      ) : detail ? (
        <>
          <section className="mb-6 flex flex-col gap-5 sm:flex-row sm:items-end">
            <div className="size-40 shrink-0 overflow-hidden rounded-2xl bg-gradient-to-br from-accent/80 to-accent-deep shadow-md">
              {detail.playlist.cover_url ? (
                <img
                  src={detail.playlist.cover_url}
                  alt={detail.playlist.name}
                  className="size-full object-cover"
                />
              ) : (
                <div className="flex size-full items-center justify-center text-white">
                  <ListMusic className="size-12" />
                </div>
              )}
            </div>
            <div className="min-w-0 flex-1">
              <span className="inline-block rounded-md bg-surface-2 px-2 py-0.5 text-[11px] text-muted">
                {detail.playlist.special_type === 5 ? "我喜欢的音乐" : "歌单"}
              </span>
              <h1 className="mt-1 text-2xl font-bold tracking-tight">{detail.playlist.name}</h1>
              <p className="mt-1 text-xs text-muted">
                {detail.playlist.creator_nickname ? `${detail.playlist.creator_nickname} · ` : ""}
                {detail.total} 首
                {detail.playlist.play_count > 0
                  ? ` · 播放 ${formatCount(detail.playlist.play_count)}`
                  : ""}
              </p>
              {detail.playlist.description ? (
                <p className="mt-2 line-clamp-2 text-xs leading-relaxed text-muted">
                  {detail.playlist.description}
                </p>
              ) : null}
              <div className="mt-4 flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  disabled={detail.tracks.length === 0}
                  onClick={onPlayAll}
                  className="flex items-center gap-1.5 rounded-full bg-accent px-4 py-2 text-xs font-medium text-white transition-colors hover:bg-accent-hover disabled:cursor-not-allowed disabled:opacity-50"
                >
                  <Play className="size-3.5" fill="currentColor" />
                  播放全部
                </button>
                <button
                  type="button"
                  disabled={detail.tracks.length === 0}
                  onClick={onShufflePlay}
                  className="flex items-center gap-1.5 rounded-full border border-border px-4 py-2 text-xs transition-colors hover:bg-hover disabled:cursor-not-allowed disabled:opacity-50"
                >
                  <Shuffle className="size-3.5" />
                  随机播放
                </button>
                {editable ? (
                  <>
                    <button
                      type="button"
                      onClick={openEdit}
                      className="flex items-center gap-1.5 rounded-full border border-border px-4 py-2 text-xs transition-colors hover:bg-hover"
                    >
                      <Pencil className="size-3.5" />
                      编辑
                    </button>
                    <button
                      type="button"
                      onClick={() => setDeleteOpen(true)}
                      className="flex items-center gap-1.5 rounded-full border border-border px-4 py-2 text-xs text-red-400 transition-colors hover:bg-hover"
                    >
                      <Trash2 className="size-3.5" />
                      删除歌单
                    </button>
                  </>
                ) : null}
              </div>
            </div>
          </section>

          <div className="rounded-2xl border border-border bg-surface px-3 py-2">
            <SongTable
              songs={detail.tracks}
              showCover
              onRemoveTrack={editable ? onRemoveTrack : undefined}
            />
          </div>
          {detail.total > detail.tracks.length ? (
            <p className="mt-3 text-center text-xs text-muted">
              仅展示前 {detail.tracks.length} 首，共 {detail.total} 首
            </p>
          ) : null}

          {editOpen ? (
            <Modal title="编辑歌单" onClose={() => setEditOpen(false)}>
              <form onSubmit={onEditSubmit} className="flex flex-col gap-3">
                <label className="flex flex-col gap-1.5 text-xs text-muted">
                  歌单名称
                  <input
                    autoFocus
                    value={editName}
                    maxLength={40}
                    onChange={(e) => setEditName(e.target.value)}
                    className="rounded-xl border border-border bg-bg px-3 py-2 text-sm text-text outline-none focus:border-accent"
                  />
                </label>
                <label className="flex flex-col gap-1.5 text-xs text-muted">
                  简介
                  <textarea
                    value={editDesc}
                    rows={4}
                    maxLength={300}
                    onChange={(e) => setEditDesc(e.target.value)}
                    placeholder="介绍一下这个歌单…"
                    className="resize-none rounded-xl border border-border bg-bg px-3 py-2 text-sm text-text outline-none focus:border-accent"
                  />
                </label>
                <div className="mt-1 flex justify-end gap-2">
                  <button
                    type="button"
                    onClick={() => setEditOpen(false)}
                    className="rounded-full border border-border px-4 py-2 text-xs transition-colors hover:bg-hover"
                  >
                    取消
                  </button>
                  <button
                    type="submit"
                    disabled={updateMutation.isPending}
                    className="flex items-center gap-1.5 rounded-full bg-accent px-4 py-2 text-xs font-medium text-white transition-colors hover:bg-accent-hover disabled:opacity-60"
                  >
                    {updateMutation.isPending ? (
                      <Loader2 className="size-3.5 animate-spin" />
                    ) : null}
                    保存
                  </button>
                </div>
              </form>
            </Modal>
          ) : null}

          {deleteOpen ? (
            <Modal title="删除歌单" onClose={() => setDeleteOpen(false)}>
              <p className="text-sm leading-relaxed text-muted">
                确定要删除歌单「<span className="font-medium text-text">{detail.playlist.name}</span>
                」吗？歌单内的曲目不会被删除，但此操作不可撤销。
              </p>
              <div className="mt-5 flex justify-end gap-2">
                <button
                  type="button"
                  onClick={() => setDeleteOpen(false)}
                  className="rounded-full border border-border px-4 py-2 text-xs transition-colors hover:bg-hover"
                >
                  取消
                </button>
                <button
                  type="button"
                  disabled={deleteMutation.isPending}
                  onClick={() => deleteMutation.mutate()}
                  className="flex items-center gap-1.5 rounded-full bg-red-500 px-4 py-2 text-xs font-medium text-white transition-colors hover:bg-red-600 disabled:opacity-60"
                >
                  {deleteMutation.isPending ? (
                    <Loader2 className="size-3.5 animate-spin" />
                  ) : null}
                  确认删除
                </button>
              </div>
            </Modal>
          ) : null}
        </>
      ) : null}
    </div>
  );
}

export function PlaylistDetail() {
  const selectedPlaylistId = useUiStore((s) => s.selectedPlaylistId);
  if (selectedPlaylistId == null) return <MyPlaylists />;
  return <PlaylistView key={selectedPlaylistId} id={selectedPlaylistId} />;
}
