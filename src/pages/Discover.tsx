import { useQuery } from "@tanstack/react-query";
import {
  ArrowRight,
  CalendarHeart,
  ListMusic,
  Play,
  Radio,
  Sparkles,
  TrendingUp,
  type LucideIcon,
} from "lucide-react";
import { tauri } from "../api/tauri";
import { PageHeader } from "../components/PageHeader";
import { PlaylistCard } from "../components/PlaylistCard";
import { SongTable } from "../components/SongTable";
import { ErrorBox, LoadingRows } from "../components/StateViews";
import { playSongs } from "../lib/play";
import { useAuthStore } from "../stores/auth";
import { useUiStore } from "../stores/ui";

interface Feature {
  title: string;
  desc: string;
  icon: LucideIcon;
  tint: string;
  action: () => void;
}

function scrollToSection(id: string) {
  document.getElementById(id)?.scrollIntoView({ behavior: "smooth", block: "start" });
}

function DailyRecommend() {
  const loggedIn = Boolean(useAuthStore((s) => s.session?.logged_in));
  const openLogin = useAuthStore((s) => s.openLogin);
  // 实测未登录也可获取推荐列表；若接口要求登录则回退到登录引导
  const query = useQuery({
    queryKey: ["recommendSongs"],
    queryFn: tauri.ncmRecommendSongs,
  });

  const today = new Intl.DateTimeFormat("zh-CN", {
    month: "long",
    day: "numeric",
    weekday: "long",
  }).format(new Date());

  return (
    <section id="daily" className="mb-8 scroll-mt-6">
      <div className="mb-3 flex items-end justify-between gap-4">
        <div>
          <h2 className="flex items-center gap-2 text-lg font-bold">
            <CalendarHeart className="size-5 text-rose-500" />
            每日推荐
          </h2>
          <p className="mt-0.5 text-xs text-muted">
            {today} · {loggedIn ? "根据你的音乐口味每日更新" : "登录后获得更贴合口味的推荐"}
          </p>
        </div>
        {query.data && query.data.length > 0 ? (
          <button
            type="button"
            onClick={() => void playSongs(query.data ?? [], 0)}
            className="flex shrink-0 items-center gap-1.5 rounded-full bg-accent px-4 py-1.5 text-xs font-medium text-white transition-colors hover:bg-accent-hover"
          >
            <Play className="size-3.5" fill="currentColor" />
            播放全部
          </button>
        ) : null}
      </div>

      <div className="rounded-2xl border border-border bg-surface p-3">
        {query.isLoading ? (
          <div className="px-2">
            <LoadingRows count={8} />
          </div>
        ) : query.isError ? (
          loggedIn ? (
            <ErrorBox
              title="每日推荐加载失败"
              message={String(query.error)}
              onRetry={() => void query.refetch()}
            />
          ) : (
            <div className="flex flex-col items-center gap-3 px-6 py-10 text-center">
              <p className="text-sm text-muted">登录后即可查看为你生成的每日推荐歌曲</p>
              <button
                type="button"
                onClick={openLogin}
                className="rounded-full bg-accent px-4 py-1.5 text-xs font-medium text-white transition-colors hover:bg-accent-hover"
              >
                扫码登录
              </button>
            </div>
          )
        ) : query.data && query.data.length > 0 ? (
          <SongTable songs={query.data} showCover />
        ) : (
          <div className="px-6 py-10 text-center text-sm text-muted">今日暂无推荐歌曲</div>
        )}
      </div>
    </section>
  );
}

function Charts() {
  const openPlaylist = useUiStore((s) => s.openPlaylist);
  const query = useQuery({
    queryKey: ["toplist"],
    queryFn: tauri.ncmToplist,
    staleTime: 10 * 60_000,
  });

  return (
    <section id="charts" className="mb-8 scroll-mt-6">
      <div className="mb-3">
        <h2 className="flex items-center gap-2 text-lg font-bold">
          <TrendingUp className="size-5 text-amber-500" />
          排行榜
        </h2>
        <p className="mt-0.5 text-xs text-muted">网易云音乐官方榜单，点击查看完整曲目</p>
      </div>

      {query.isLoading ? (
        <div className="grid grid-cols-2 gap-4 sm:grid-cols-3 lg:grid-cols-5">
          {Array.from({ length: 5 }, (_, i) => (
            <div key={i} className="flex flex-col gap-2">
              <div className="aspect-square w-full animate-pulse rounded-xl bg-surface-2" />
              <div className="h-3 w-2/3 animate-pulse rounded-full bg-surface-2" />
            </div>
          ))}
        </div>
      ) : query.isError ? (
        <ErrorBox
          title="排行榜加载失败"
          message={String(query.error)}
          onRetry={() => void query.refetch()}
        />
      ) : (
        <div className="grid grid-cols-2 gap-4 sm:grid-cols-3 lg:grid-cols-5">
          {(query.data ?? []).slice(0, 10).map((chart) => (
            <PlaylistCard
              key={chart.id}
              coverUrl={chart.cover_url}
              name={chart.name}
              subtitle={[chart.update_frequency, `${chart.track_count} 首`]
                .filter(Boolean)
                .join(" · ")}
              onClick={() => openPlaylist(chart.id)}
            />
          ))}
        </div>
      )}
    </section>
  );
}

export function Discover() {
  const setPage = useUiStore((s) => s.setPage);
  const goToPlaylists = useUiStore((s) => s.goToPlaylists);
  const loggedIn = Boolean(useAuthStore((s) => s.session?.logged_in));
  const openLogin = useAuthStore((s) => s.openLogin);

  const features: Feature[] = [
    {
      title: "每日推荐",
      desc: "每日更新的个性化推荐歌曲",
      icon: CalendarHeart,
      tint: "bg-rose-500/12 text-rose-500",
      action: () => scrollToSection("daily"),
    },
    {
      title: "私人 FM",
      desc: "无限播放，只为你推荐",
      icon: Radio,
      tint: "bg-sky-500/12 text-sky-500",
      action: () => setPage("fm"),
    },
    {
      title: "AI 推歌台",
      desc: "懂你的 AI 电台，边听边进化",
      icon: Sparkles,
      tint: "bg-violet-500/12 text-violet-500",
      action: () => setPage("ai"),
    },
    {
      title: "排行榜",
      desc: "飙升榜、热歌榜、新歌榜等官方榜单",
      icon: TrendingUp,
      tint: "bg-amber-500/12 text-amber-500",
      action: () => scrollToSection("charts"),
    },
    {
      title: "我的歌单",
      desc: "登录后查看创建与收藏的歌单",
      icon: ListMusic,
      tint: "bg-emerald-500/12 text-emerald-500",
      action: () => {
        if (loggedIn) goToPlaylists();
        else openLogin();
      },
    },
  ];

  return (
    <div className="mx-auto max-w-5xl px-8 py-8">
      <PageHeader title="发现音乐" description="每日推荐、排行榜与我的歌单" />

      {/* Hero */}
      <section className="relative mb-6 overflow-hidden rounded-3xl bg-gradient-to-br from-accent via-accent to-accent-deep p-7 text-white shadow-sm">
        <div className="relative z-10 max-w-xl">
          <div className="mb-2 inline-flex items-center gap-1.5 rounded-full bg-white/15 px-2.5 py-1 text-[11px] font-medium">
            <Sparkles className="size-3" />
            网易云音乐 · Ubuntu 桌面版
          </div>
          <h2 className="text-2xl font-bold">听见每一天的好音乐</h2>
          <p className="mt-2 text-sm leading-relaxed text-white/85">
            根据你的口味每日推荐歌曲，畅听私人 FM 与官方排行榜，管理你的歌单与本地音乐；
            支持桌面歌词、全局媒体键与无损音质播放。
          </p>
        </div>
        <div className="pointer-events-none absolute -right-10 -bottom-16 size-60 rounded-full bg-white/10 blur-2xl" />
        <div className="pointer-events-none absolute top-6 right-16 size-24 rounded-full bg-white/10 blur-xl" />
      </section>

      {/* 功能入口 */}
      <div className="mb-8 grid grid-cols-2 gap-4 lg:grid-cols-5">
        {features.map((feature) => {
          const Icon = feature.icon;
          return (
            <button
              key={feature.title}
              type="button"
              onClick={feature.action}
              className="group flex flex-col items-start rounded-2xl border border-border bg-surface p-4 text-left transition-all hover:-translate-y-0.5 hover:shadow-md"
            >
              <div className={`mb-3 flex size-10 items-center justify-center rounded-xl ${feature.tint}`}>
                <Icon className="size-5" />
              </div>
              <div className="flex w-full items-center justify-between">
                <span className="text-sm font-semibold">{feature.title}</span>
                <ArrowRight className="size-4 -translate-x-1 text-muted opacity-0 transition-all group-hover:translate-x-0 group-hover:opacity-100" />
              </div>
              <span className="mt-1 text-xs leading-relaxed text-muted">{feature.desc}</span>
            </button>
          );
        })}
      </div>

      <Charts />
      <DailyRecommend />
    </div>
  );
}
