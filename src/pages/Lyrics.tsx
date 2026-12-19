import { useEffect, useMemo, useRef } from "react";
import { useQuery } from "@tanstack/react-query";
import { ChevronDown, Music2 } from "lucide-react";
import { tauri } from "../api/tauri";
import { ErrorBox, LoadingRows } from "../components/StateViews";
import { cn } from "../lib/format";
import { findCurrentLineIndex, parseLrc } from "../lib/lyric";
import { usePlayerStore } from "../stores/player";
import { useUiStore } from "../stores/ui";

/** 应用内沉浸歌词页：随真实播放进度逐行高亮，点击任意行跳转播放。 */
export function Lyrics() {
  const state = usePlayerStore((s) => s.state);
  const seek = usePlayerStore((s) => s.seek);
  const closeLyrics = useUiStore((s) => s.closeLyrics);

  const track = state?.track ?? null;
  const status = state?.status ?? "idle";
  const position = state?.position_ms ?? 0;

  const lyricQuery = useQuery({
    queryKey: ["lyric", track?.id ?? null],
    queryFn: () => tauri.ncmLyric(track!.id),
    enabled: track != null && !track.local_path,
    staleTime: Infinity,
  });

  const lines = useMemo(
    () => (lyricQuery.data ? parseLrc(lyricQuery.data.lrc, lyricQuery.data.tlyric) : []),
    [lyricQuery.data],
  );
  const currentIndex = useMemo(
    () => findCurrentLineIndex(lines, position),
    [lines, position],
  );

  const scrollRef = useRef<HTMLDivElement>(null);
  const lineRefs = useRef(new Map<number, HTMLButtonElement>());
  const lastTrackId = useRef<number | null>(null);

  // 切换曲目时回到顶部
  useEffect(() => {
    if (lastTrackId.current === (track?.id ?? null)) return;
    lastTrackId.current = track?.id ?? null;
    scrollRef.current?.scrollTo({ top: 0 });
  }, [track?.id]);

  // 当前行变化时将它滚动到容器中部
  useEffect(() => {
    if (currentIndex < 0) return;
    const container = scrollRef.current;
    const el = lineRefs.current.get(currentIndex);
    if (!container || !el) return;
    const top = el.offsetTop - container.clientHeight / 2 + el.clientHeight / 2;
    container.scrollTo({ top: Math.max(top, 0), behavior: "smooth" });
  }, [currentIndex]);

  if (!track) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-4 px-8 text-center">
        <div className="flex size-16 items-center justify-center rounded-2xl bg-surface-2 text-muted">
          <Music2 className="size-8" />
        </div>
        <div>
          <div className="text-base font-medium text-text">暂无播放中的歌曲</div>
          <div className="mt-1 text-sm text-muted">从歌单、榜单或搜索中选择一首歌曲即可查看歌词</div>
        </div>
        <button
          type="button"
          onClick={closeLyrics}
          className="rounded-lg border border-border px-4 py-1.5 text-sm transition-colors hover:bg-hover"
        >
          返回
        </button>
      </div>
    );
  }

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex shrink-0 items-center justify-between border-b border-border/60 px-6 py-3">
        <button
          type="button"
          onClick={closeLyrics}
          title="返回"
          aria-label="返回"
          className="flex items-center gap-1.5 rounded-lg px-2 py-1 text-sm text-muted transition-colors hover:bg-hover hover:text-text"
        >
          <ChevronDown className="size-4" />
          收起歌词
        </button>
        <div className="truncate px-4 text-sm font-medium text-text">{track.name}</div>
        <div className="w-20 shrink-0" />
      </div>

      <div className="grid min-h-0 flex-1 gap-8 px-8 py-6 lg:grid-cols-[minmax(220px,300px)_minmax(0,1fr)]">
        {/* 左：封面与曲目信息 */}
        <div className="hidden flex-col items-center gap-4 lg:flex">
          <div className="aspect-square w-full max-w-[280px] overflow-hidden rounded-2xl bg-surface-2 shadow-2xl shadow-black/40">
            {track.cover_url ? (
              <img src={track.cover_url} alt="" className="size-full object-cover" />
            ) : (
              <div className="flex size-full items-center justify-center">
                <Music2 className="size-10 text-muted" />
              </div>
            )}
          </div>
          <div className="w-full max-w-[280px] text-center">
            <div className="truncate text-lg font-semibold text-text">{track.name}</div>
            <div className="mt-1 truncate text-sm text-muted">{track.artists}</div>
            <div className="mt-0.5 truncate text-xs text-muted/80">{track.album}</div>
            <div className="mt-3 text-xs text-accent">
              {status === "buffering"
                ? "缓冲中…"
                : status === "error"
                  ? (state?.error ?? "播放失败")
                  : status === "paused"
                    ? "已暂停"
                    : status === "playing"
                      ? "正在播放"
                      : status === "stopped"
                        ? "已停止"
                        : ""}
            </div>
          </div>
        </div>

        {/* 右：歌词滚动区 */}
        <div className="relative min-h-0">
          <div
            ref={scrollRef}
            className="h-full overflow-y-auto pr-2 [mask-image:linear-gradient(to_bottom,transparent,black_8%,black_92%,transparent)] [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
          >
            {lyricQuery.isPending ? (
              <div className="pt-10">
                <LoadingRows count={6} />
              </div>
            ) : lyricQuery.isError ? (
              <ErrorBox
                message={`歌词加载失败：${String(lyricQuery.error)}`}
                onRetry={() => void lyricQuery.refetch()}
              />
            ) : lines.length === 0 ? (
              <div className="flex h-full flex-col items-center justify-center gap-2 text-center">
                <div className="text-2xl font-semibold text-text">暂无歌词</div>
                <div className="text-sm text-muted">这首歌可能是纯音乐，或暂无可用歌词</div>
              </div>
            ) : (
              <div className="flex flex-col items-center px-4">
                <div className="h-[32vh] shrink-0" aria-hidden />
                {lines.map((line, index) => {
                  const active = index === currentIndex;
                  const passed = index < currentIndex;
                  return (
                    <button
                      key={`${line.timeMs}-${index}`}
                      ref={(el) => {
                        if (el) lineRefs.current.set(index, el);
                        else lineRefs.current.delete(index);
                      }}
                      type="button"
                      onClick={() => void seek(line.timeMs)}
                      className="group w-full max-w-3xl shrink-0 rounded-xl px-4 py-2.5 text-center transition-all duration-300"
                    >
                      <div
                        className={cn(
                          "transition-all duration-300",
                          active
                            ? "scale-[1.06] text-2xl font-bold text-text"
                            : passed
                              ? "text-base text-muted/60 group-hover:text-text"
                              : "text-base text-muted group-hover:text-text",
                        )}
                      >
                        {line.text}
                      </div>
                      {line.translation ? (
                        <div
                          className={cn(
                            "mt-1 transition-all duration-300",
                            active
                              ? "text-base font-medium text-accent"
                              : "text-xs text-muted/60 group-hover:text-muted",
                          )}
                        >
                          {line.translation}
                        </div>
                      ) : null}
                    </button>
                  );
                })}
                <div className="h-[32vh] shrink-0" aria-hidden />
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
