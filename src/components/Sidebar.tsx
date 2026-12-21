import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Compass,
  Crown,
  FolderOpen,
  Heart,
  ListMusic,
  LogIn,
  LogOut,
  Music2,
  Radio,
  Search,
  Settings,
  Sparkles,
  type LucideIcon,
} from "lucide-react";
import { tauri } from "../api/tauri";
import { cn } from "../lib/format";
import { useAuthStore } from "../stores/auth";
import { useUiStore, type PageKey } from "../stores/ui";

interface NavItem {
  key: PageKey;
  label: string;
  icon: LucideIcon;
}

const discoverNav: NavItem[] = [
  { key: "discover", label: "发现音乐", icon: Compass },
  { key: "fm", label: "私人 FM", icon: Radio },
  { key: "ai", label: "AI 推歌台", icon: Sparkles },
  { key: "search", label: "搜索", icon: Search },
];

const libraryNav: NavItem[] = [
  { key: "playlist", label: "歌单", icon: ListMusic },
  { key: "local", label: "本地音乐", icon: FolderOpen },
];

function NavButton({ item }: { item: NavItem }) {
  const page = useUiStore((s) => s.page);
  const setPage = useUiStore((s) => s.setPage);
  const goToPlaylists = useUiStore((s) => s.goToPlaylists);
  const Icon = item.icon;
  const active = page === item.key;

  return (
    <button
      type="button"
      onClick={() => (item.key === "playlist" ? goToPlaylists() : setPage(item.key))}
      className={cn(
        "flex w-full items-center gap-3 rounded-lg px-3 py-2 text-sm transition-colors",
        "hover:bg-hover",
        active ? "bg-hover font-semibold text-accent" : "text-text",
      )}
    >
      <Icon className="size-4 shrink-0" />
      <span className="truncate">{item.label}</span>
    </button>
  );
}

export function Sidebar() {
  const queryClient = useQueryClient();
  const openLogin = useAuthStore((s) => s.openLogin);
  const logout = useAuthStore((s) => s.logout);
  const session = useAuthStore((s) => s.session);
  const openPlaylist = useUiStore((s) => s.openPlaylist);
  const goToPlaylists = useUiStore((s) => s.goToPlaylists);

  const loggedIn = Boolean(session?.logged_in);
  const user = session?.user ?? null;

  const playlists = useQuery({
    queryKey: ["userPlaylists"],
    queryFn: () => tauri.ncmUserPlaylists(),
    enabled: loggedIn,
  });
  const likedPlaylist = playlists.data?.find((p) => p.special_type === 5);

  const onLikedClick = () => {
    if (!loggedIn) {
      openLogin();
      return;
    }
    if (likedPlaylist) openPlaylist(likedPlaylist.id);
    else goToPlaylists();
  };

  const onLogout = async () => {
    await logout();
    queryClient.removeQueries({ queryKey: ["userPlaylists"] });
    queryClient.removeQueries({ queryKey: ["recommendSongs"] });
  };

  return (
    <aside className="flex w-56 shrink-0 flex-col border-r border-border bg-sidebar">
      {/* Logo */}
      <div className="flex items-center gap-3 px-4 pt-5 pb-4">
        <div className="flex size-9 items-center justify-center rounded-xl bg-accent text-white shadow-sm">
          <Music2 className="size-5" />
        </div>
        <div className="min-w-0">
          <div className="truncate text-sm font-bold">网易云音乐</div>
          <div className="truncate text-[11px] text-muted">Ubuntu 桌面版</div>
        </div>
      </div>

      {/* 主导航 */}
      <nav className="flex flex-col gap-1 overflow-y-auto px-2">
        <div className="px-3 pt-2 pb-1 text-[11px] font-semibold tracking-wider text-muted uppercase">
          在线音乐
        </div>
        {discoverNav.map((item) => (
          <NavButton key={item.key} item={item} />
        ))}

        <div className="px-3 pt-4 pb-1 text-[11px] font-semibold tracking-wider text-muted uppercase">
          我的音乐
        </div>
        {libraryNav.map((item) => (
          <NavButton key={item.key} item={item} />
        ))}
        <button
          type="button"
          onClick={onLikedClick}
          title={likedPlaylist ? `${likedPlaylist.name}（${likedPlaylist.track_count} 首）` : "我喜欢的音乐"}
          className="flex w-full items-center gap-3 rounded-lg px-3 py-2 text-sm text-text transition-colors hover:bg-hover"
        >
          <Heart className="size-4 shrink-0 text-accent" />
          <span className="truncate">我喜欢的音乐</span>
        </button>
      </nav>

      <div className="flex-1" />

      {/* 账号 */}
      <div className="border-t border-border p-2">
        {loggedIn && user ? (
          <div className="flex items-center gap-2 rounded-lg px-1.5 py-1.5">
            {user.avatar_url ? (
              <img
                src={user.avatar_url}
                alt={user.nickname}
                className="size-8 shrink-0 rounded-full object-cover"
              />
            ) : (
              <div className="flex size-8 shrink-0 items-center justify-center rounded-full bg-surface-2">
                <Music2 className="size-4 text-muted" />
              </div>
            )}
            <div className="min-w-0 flex-1">
              <div className="truncate text-sm font-medium">{user.nickname}</div>
              <div className="flex items-center gap-1 text-[11px] text-muted">
                {user.vip_type > 0 ? (
                  <>
                    <Crown className="size-3 text-amber-500" />
                    <span>黑胶 VIP</span>
                  </>
                ) : (
                  <span>网易云用户</span>
                )}
              </div>
            </div>
            <button
              type="button"
              title="退出登录"
              aria-label="退出登录"
              onClick={() => void onLogout()}
              className="shrink-0 rounded-full p-1.5 text-muted transition-colors hover:bg-hover hover:text-text"
            >
              <LogOut className="size-4" />
            </button>
          </div>
        ) : (
          <button
            type="button"
            onClick={openLogin}
            className="flex w-full items-center justify-center gap-2 rounded-lg bg-accent px-3 py-2 text-sm font-medium text-white transition-colors hover:bg-accent-hover"
          >
            <LogIn className="size-4" />
            登录网易云音乐
          </button>
        )}
      </div>

      {/* 底部设置入口 */}
      <div className="border-t border-border p-2">
        <NavButton item={{ key: "settings", label: "设置", icon: Settings }} />
      </div>
    </aside>
  );
}
