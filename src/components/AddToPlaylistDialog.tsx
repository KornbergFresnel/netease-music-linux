import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ListMusic, Loader2, X } from "lucide-react";
import { tauri, type Song } from "../api/tauri";
import { errorText } from "../lib/format";
import { useAuthStore } from "../stores/auth";
import { toast } from "../stores/toast";

/** 把一首网易云歌曲添加到当前用户的自建歌单（弹出选择列表） */
export function AddToPlaylistDialog({
  song,
  onClose,
}: {
  song: Song | null;
  onClose: () => void;
}) {
  const queryClient = useQueryClient();
  const userId = useAuthStore((s) => s.session?.user?.user_id ?? null);
  const open = song != null;

  const playlists = useQuery({
    queryKey: ["userPlaylists"],
    queryFn: () => tauri.ncmUserPlaylists(),
    enabled: open && userId != null,
  });

  const mutation = useMutation({
    mutationFn: ({ playlistId, trackId }: { playlistId: number; trackId: number }) =>
      tauri.ncmPlaylistAddTracks(playlistId, [trackId]),
    onSuccess: (_data, vars) => {
      const target = playlists.data?.find((p) => p.id === vars.playlistId);
      toast(`已添加到「${target?.name ?? "歌单"}」`, "success");
      void queryClient.invalidateQueries({ queryKey: ["playlist", vars.playlistId] });
      void queryClient.invalidateQueries({ queryKey: ["userPlaylists"] });
      onClose();
    },
    onError: (err) => toast(`添加到歌单失败：${errorText(err)}`, "error"),
  });

  if (!song) return null;

  // 仅展示当前用户创建且非「我喜欢的音乐」的普通歌单
  const ownPlaylists = (playlists.data ?? []).filter(
    (p) => p.special_type !== 5 && (userId == null || p.creator_id === userId || p.creator_id === 0),
  );

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4"
      onClick={onClose}
      role="presentation"
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label="添加到歌单"
        className="w-full max-w-sm rounded-2xl border border-border bg-surface p-4 shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="mb-3 flex items-start justify-between gap-3">
          <div className="min-w-0">
            <h2 className="text-sm font-semibold">添加到歌单</h2>
            <p className="mt-0.5 truncate text-xs text-muted" title={song.name}>
              {song.name} · {song.artists}
            </p>
          </div>
          <button
            type="button"
            aria-label="关闭"
            onClick={onClose}
            className="rounded-full p-1 text-muted transition-colors hover:bg-hover hover:text-text"
          >
            <X className="size-4" />
          </button>
        </div>

        {playlists.isLoading ? (
          <div className="flex items-center justify-center gap-2 py-8 text-xs text-muted">
            <Loader2 className="size-4 animate-spin" />
            加载歌单中…
          </div>
        ) : playlists.isError ? (
          <div className="py-6 text-center text-xs text-muted">
            歌单加载失败：{errorText(playlists.error)}
          </div>
        ) : ownPlaylists.length === 0 ? (
          <div className="py-8 text-center text-xs text-muted">
            暂无可添加的自建歌单，请先在「歌单」页创建歌单
          </div>
        ) : (
          <div className="flex max-h-72 flex-col gap-1 overflow-y-auto">
            {ownPlaylists.map((playlist) => (
              <button
                key={playlist.id}
                type="button"
                disabled={mutation.isPending}
                onClick={() => mutation.mutate({ playlistId: playlist.id, trackId: song.id })}
                className="flex items-center gap-3 rounded-lg px-2 py-2 text-left text-sm transition-colors hover:bg-hover disabled:cursor-wait disabled:opacity-60"
              >
                <div className="flex size-9 shrink-0 items-center justify-center overflow-hidden rounded-md bg-surface-2">
                  {playlist.cover_url ? (
                    <img src={playlist.cover_url} alt="" className="size-full object-cover" />
                  ) : (
                    <ListMusic className="size-4 text-muted" />
                  )}
                </div>
                <span className="min-w-0 flex-1">
                  <span className="block truncate font-medium">{playlist.name}</span>
                  <span className="block text-xs text-muted">{playlist.track_count} 首</span>
                </span>
                {mutation.isPending && mutation.variables?.playlistId === playlist.id ? (
                  <Loader2 className="size-4 shrink-0 animate-spin text-accent" />
                ) : null}
              </button>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
