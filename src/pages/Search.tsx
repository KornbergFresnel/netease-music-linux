import { useState, type FormEvent } from "react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { ChevronLeft, ChevronRight, Search as SearchIcon } from "lucide-react";
import { tauri } from "../api/tauri";
import { PageHeader } from "../components/PageHeader";
import { SongTable } from "../components/SongTable";
import { ErrorBox, LoadingRows } from "../components/StateViews";

const PAGE_SIZE = 30;

export function Search() {
  const [keyword, setKeyword] = useState("");
  const [submitted, setSubmitted] = useState<string | null>(null);
  const [offset, setOffset] = useState(0);

  const query = useQuery({
    queryKey: ["search", submitted, offset],
    queryFn: () => tauri.ncmSearch(submitted ?? "", PAGE_SIZE, offset),
    enabled: Boolean(submitted),
    placeholderData: keepPreviousData,
  });

  const onSubmit = (event: FormEvent) => {
    event.preventDefault();
    const trimmed = keyword.trim();
    if (!trimmed) return;
    setOffset(0);
    setSubmitted(trimmed);
  };

  const result = query.data;
  const canPrev = offset > 0;
  const canNext = Boolean(result?.has_more);

  return (
    <div className="mx-auto max-w-5xl px-8 py-8">
      <PageHeader title="搜索" description="按歌名、歌手或专辑搜索网易云曲库" />

      <form onSubmit={onSubmit} className="mb-6 flex max-w-xl items-center gap-2">
        <div className="flex min-w-0 flex-1 items-center gap-2 rounded-xl border border-border bg-surface px-3 py-2 focus-within:border-accent">
          <SearchIcon className="size-4 shrink-0 text-muted" />
          <input
            type="search"
            value={keyword}
            onChange={(e) => setKeyword(e.target.value)}
            placeholder="搜索歌曲、歌手、专辑…"
            className="min-w-0 flex-1 bg-transparent text-sm outline-none placeholder:text-muted"
          />
        </div>
        <button
          type="submit"
          className="rounded-xl bg-accent px-4 py-2 text-sm font-medium text-white transition-colors hover:bg-accent-hover"
        >
          搜索
        </button>
      </form>

      {!submitted ? (
        <div className="rounded-2xl border border-dashed border-border bg-surface px-6 py-12 text-center text-sm text-muted">
          输入关键词开始搜索，例如「周杰伦 晴天」「起风了」
        </div>
      ) : query.isError && !result ? (
        <ErrorBox
          title="搜索失败"
          message={String(query.error)}
          onRetry={() => void query.refetch()}
        />
      ) : query.isLoading ? (
        <div className="rounded-2xl border border-border bg-surface px-3 py-3">
          <LoadingRows count={8} />
        </div>
      ) : result ? (
        <div>
          <div className="mb-3 flex items-center justify-between gap-4 text-xs text-muted">
            <span>
              关键词「<span className="font-medium text-text">{submitted}</span>」共找到{" "}
              <span className="font-medium text-text">{result.song_count}</span> 首歌曲
              {query.isFetching ? "（更新中…）" : ""}
            </span>
            {offset > 0 ? <span>第 {offset + 1} 首起</span> : null}
          </div>

          <div className="rounded-2xl border border-border bg-surface px-3 py-2">
            <SongTable songs={result.songs} offset={offset} showCover />
          </div>

          {result.songs.length > 0 ? (
            <div className="mt-4 flex items-center justify-center gap-3">
              <button
                type="button"
                disabled={!canPrev}
                onClick={() => setOffset((o) => Math.max(0, o - PAGE_SIZE))}
                className="flex items-center gap-1 rounded-lg border border-border px-3 py-1.5 text-xs transition-colors hover:bg-hover disabled:cursor-not-allowed disabled:opacity-40"
              >
                <ChevronLeft className="size-3.5" />
                上一页
              </button>
              <span className="text-xs text-muted">第 {Math.floor(offset / PAGE_SIZE) + 1} 页</span>
              <button
                type="button"
                disabled={!canNext}
                onClick={() => setOffset((o) => o + PAGE_SIZE)}
                className="flex items-center gap-1 rounded-lg border border-border px-3 py-1.5 text-xs transition-colors hover:bg-hover disabled:cursor-not-allowed disabled:opacity-40"
              >
                下一页
                <ChevronRight className="size-3.5" />
              </button>
            </div>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
