import { useEffect, useMemo, useState, type FormEvent } from "react";
import {
  FolderOpen,
  Loader2,
  Music2,
  Play,
  Plus,
  RefreshCw,
  Search,
  Volume2,
  X,
} from "lucide-react";
import { tauri, type LocalTrack } from "../api/tauri";
import { PageHeader } from "../components/PageHeader";
import { cn, errorText, formatDuration } from "../lib/format";
import { localCoverUrl, playLocalTracks } from "../lib/play";
import { usePlayerStore } from "../stores/player";
import { toast } from "../stores/toast";

export function LocalMusic() {
  const [dirs, setDirs] = useState<string[]>([]);
  const [dirsLoaded, setDirsLoaded] = useState(false);
  const [newDir, setNewDir] = useState("");
  const [tracks, setTracks] = useState<LocalTrack[]>([]);
  const [errors, setErrors] = useState<string[]>([]);
  const [scanning, setScanning] = useState(false);
  const [scanned, setScanned] = useState(false);
  const [filter, setFilter] = useState("");
  const [dirError, setDirError] = useState<string | null>(null);
  const currentTrackId = usePlayerStore((s) => s.state?.track?.id ?? null);

  useEffect(() => {
    let cancelled = false;
    tauri
      .localMusicDirs()
      .then((list) => {
        if (cancelled) return;
        setDirs(list);
        setDirsLoaded(true);
      })
      .catch((err) => {
        if (cancelled) return;
        setDirError(errorText(err));
        setDirsLoaded(true);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const persistDirs = async (next: string[]) => {
    try {
      const normalized = await tauri.localMusicSetDirs(next);
      setDirs(normalized);
      setDirError(null);
    } catch (err) {
      const message = errorText(err);
      setDirError(message);
      toast(`保存目录失败：${message}`, "error");
    }
  };

  const onAddDir = async (event?: FormEvent) => {
    event?.preventDefault();
    const trimmed = newDir.trim();
    if (!trimmed) return;
    await persistDirs([...dirs, trimmed]);
    setNewDir("");
  };

  const onRemoveDir = async (dir: string) => {
    await persistDirs(dirs.filter((item) => item !== dir));
  };

  const onScan = async () => {
    if (dirs.length === 0) {
      toast("请先添加至少一个音乐目录", "info");
      return;
    }
    setScanning(true);
    setDirError(null);
    try {
      const result = await tauri.localMusicScan(dirs);
      setDirs(result.dirs);
      setTracks(result.tracks);
      setErrors(result.errors);
      setScanned(true);
      toast(
        `扫描完成：共 ${result.tracks.length} 首本地音频` +
          (result.errors.length > 0 ? `（${result.errors.length} 条提示）` : ""),
        result.errors.length > 0 ? "info" : "success",
      );
    } catch (err) {
      const message = errorText(err);
      setDirError(message);
      toast(`扫描失败：${message}`, "error");
    } finally {
      setScanning(false);
    }
  };

  const visible = useMemo(() => {
    const keyword = filter.trim().toLowerCase();
    if (!keyword) return tracks;
    return tracks.filter((track) =>
      [track.title, track.artist, track.album, track.file_name].some((field) =>
        field.toLowerCase().includes(keyword),
      ),
    );
  }, [tracks, filter]);

  const onPlay = (index: number) => {
    void playLocalTracks(visible, index).catch((err) =>
      toast(`播放失败：${errorText(err)}`, "error"),
    );
  };

  return (
    <div className="mx-auto max-w-5xl px-8 py-8">
      <PageHeader
        title="本地音乐"
        description="扫描本地音乐目录并直接播放（支持 MP3 / FLAC / M4A / MP4 / OGG / WAV）"
      />

      <section className="mb-6 rounded-2xl border border-border bg-surface p-5">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h2 className="text-sm font-semibold">音乐目录</h2>
            <p className="mt-0.5 text-xs text-muted">
              递归扫描所选目录，读取标签与内嵌封面；文件保留在原位置，不复制不入库。
            </p>
          </div>
          <button
            type="button"
            onClick={() => void onScan()}
            disabled={scanning || dirs.length === 0}
            className="flex items-center gap-1.5 rounded-full bg-accent px-4 py-2 text-xs font-medium text-white transition-colors hover:bg-accent-hover disabled:cursor-not-allowed disabled:opacity-50"
          >
            {scanning ? (
              <Loader2 className="size-3.5 animate-spin" />
            ) : (
              <RefreshCw className="size-3.5" />
            )}
            {scanning ? "扫描中…" : scanned ? "重新扫描" : "开始扫描"}
          </button>
        </div>

        <div className="mt-4 flex flex-wrap gap-2">
          {!dirsLoaded ? (
            <span className="text-xs text-muted">读取目录配置中…</span>
          ) : dirs.length === 0 ? (
            <span className="text-xs text-muted">尚未添加目录，可在下方输入路径添加</span>
          ) : (
            dirs.map((dir) => (
              <span
                key={dir}
                className="flex max-w-full items-center gap-1.5 rounded-full border border-border bg-surface-2 py-1 pr-1 pl-3 text-xs"
              >
                <FolderOpen className="size-3.5 shrink-0 text-muted" />
                <span className="max-w-72 truncate" title={dir}>
                  {dir}
                </span>
                <button
                  type="button"
                  title="移除目录"
                  aria-label={`移除目录 ${dir}`}
                  onClick={() => void onRemoveDir(dir)}
                  className="rounded-full p-0.5 text-muted transition-colors hover:bg-hover hover:text-text"
                >
                  <X className="size-3.5" />
                </button>
              </span>
            ))
          )}
        </div>

        <form onSubmit={(e) => void onAddDir(e)} className="mt-4 flex max-w-xl items-center gap-2">
          <input
            value={newDir}
            onChange={(e) => setNewDir(e.target.value)}
            placeholder="输入目录路径，例如 ~/Music 或 /home/user/Music"
            aria-label="音乐目录路径"
            className="min-w-0 flex-1 rounded-xl border border-border bg-bg px-3 py-2 text-xs outline-none focus:border-accent"
          />
          <button
            type="submit"
            disabled={!newDir.trim()}
            className="flex items-center gap-1 rounded-xl border border-border px-3 py-2 text-xs transition-colors hover:bg-hover disabled:cursor-not-allowed disabled:opacity-50"
          >
            <Plus className="size-3.5" />
            添加目录
          </button>
        </form>

        {dirError ? <p className="mt-2 text-xs text-red-400">{dirError}</p> : null}

        {errors.length > 0 ? (
          <div className="mt-4 rounded-xl bg-amber-500/10 p-3 text-xs text-amber-500">
            <div className="mb-1 font-medium">扫描提示（{errors.length} 条）</div>
            <ul className="list-disc space-y-0.5 pl-4">
              {errors.slice(0, 5).map((message, index) => (
                <li key={index} className="break-all">
                  {message}
                </li>
              ))}
            </ul>
            {errors.length > 5 ? <div className="mt-1">… 另有 {errors.length - 5} 条提示</div> : null}
          </div>
        ) : null}
      </section>

      {scanned && tracks.length > 0 ? (
        <>
          <div className="mb-3 flex flex-wrap items-center justify-between gap-3">
            <div className="text-xs text-muted">
              共 <span className="font-medium text-text">{tracks.length}</span> 首本地音频
              {visible.length !== tracks.length ? `，筛选出 ${visible.length} 首` : ""}
            </div>
            <div className="flex w-64 max-w-full items-center gap-2 rounded-xl border border-border bg-surface px-3 py-1.5 focus-within:border-accent">
              <Search className="size-3.5 shrink-0 text-muted" />
              <input
                value={filter}
                onChange={(e) => setFilter(e.target.value)}
                placeholder="筛选歌名、歌手、专辑或文件名…"
                aria-label="筛选本地曲目"
                className="min-w-0 flex-1 bg-transparent text-xs outline-none placeholder:text-muted"
              />
              {filter ? (
                <button
                  type="button"
                  aria-label="清空筛选"
                  onClick={() => setFilter("")}
                  className="rounded-full p-0.5 text-muted hover:text-text"
                >
                  <X className="size-3.5" />
                </button>
              ) : null}
            </div>
          </div>

          {visible.length === 0 ? (
            <div className="rounded-2xl border border-dashed border-border bg-surface px-6 py-12 text-center text-sm text-muted">
              没有匹配「{filter}」的本地曲目
            </div>
          ) : (
            <div className="rounded-2xl border border-border bg-surface px-3 py-2">
              {visible.map((track, index) => {
                const active = currentTrackId === track.id;
                const cover = localCoverUrl(track.cover_path);
                return (
                  <div
                    key={track.id}
                    className={cn(
                      "group relative grid grid-cols-[2rem_minmax(0,1fr)_auto] items-center gap-3 rounded-lg px-2 py-2 text-sm transition-colors hover:bg-hover md:grid-cols-[2rem_minmax(0,2fr)_minmax(0,1.2fr)_auto]",
                      active && "text-accent",
                    )}
                  >
                    <button
                      type="button"
                      aria-label={`播放 ${track.title}`}
                      onClick={() => onPlay(index)}
                      className="absolute inset-0 rounded-lg focus:outline-none focus-visible:ring-1 focus-visible:ring-accent"
                    />
                    <span className="pointer-events-none relative flex size-6 items-center justify-end text-xs tabular-nums text-muted">
                      {active ? (
                        <Volume2 className="size-4 text-accent" />
                      ) : (
                        <>
                          <span className="group-hover:hidden">{index + 1}</span>
                          <Play
                            className="hidden size-4 text-text group-hover:block"
                            fill="currentColor"
                          />
                        </>
                      )}
                    </span>
                    <span className="pointer-events-none relative flex min-w-0 items-center gap-3">
                      <span className="flex size-10 shrink-0 items-center justify-center overflow-hidden rounded-md bg-surface-2">
                        {cover ? (
                          <img
                            src={cover}
                            alt=""
                            loading="lazy"
                            className="size-full object-cover"
                          />
                        ) : (
                          <Music2 className="size-4 text-muted" />
                        )}
                      </span>
                      <span className="min-w-0">
                        <span className="block truncate font-medium" title={track.path}>
                          {track.title}
                        </span>
                        <span className="block truncate text-xs text-muted">
                          {track.artist}
                          <span className="hidden sm:inline"> · {track.file_name}</span>
                        </span>
                      </span>
                    </span>
                    <span className="pointer-events-none relative hidden min-w-0 truncate text-xs text-muted md:block">
                      {track.album}
                    </span>
                    <span className="relative w-10 text-right text-xs tabular-nums text-muted">
                      {track.duration_ms > 0 ? formatDuration(track.duration_ms) : "--:--"}
                    </span>
                  </div>
                );
              })}
            </div>
          )}
        </>
      ) : scanned && tracks.length === 0 ? (
        <div className="rounded-2xl border border-dashed border-border bg-surface px-6 py-12 text-center text-sm text-muted">
          未在所选目录中找到受支持的音频文件
        </div>
      ) : (
        <div className="flex flex-col items-center gap-2 rounded-2xl border border-dashed border-border bg-surface px-6 py-12 text-center text-sm text-muted">
          <FolderOpen className="size-6 text-muted" />
          {dirs.length === 0
            ? "添加音乐目录后点击「开始扫描」即可发现本地音乐"
            : "点击「开始扫描」扫描已添加的音乐目录"}
        </div>
      )}
    </div>
  );
}
