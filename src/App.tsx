import { useEffect } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { onAiStationState, onPlayerState, onTrayAction } from "./api/tauri";
import { LoginModal } from "./components/LoginModal";
import { Toaster } from "./components/Toaster";
import { PlayerBar } from "./components/PlayerBar";
import { Sidebar } from "./components/Sidebar";
import { initDeeplink } from "./lib/deeplink";
import { AiStation } from "./pages/AiStation";
import { Discover } from "./pages/Discover";
import { LocalMusic } from "./pages/LocalMusic";
import { Lyrics } from "./pages/Lyrics";
import { PlaylistDetail } from "./pages/PlaylistDetail";
import { PrivateFm } from "./pages/PrivateFm";
import { Search } from "./pages/Search";
import { Settings } from "./pages/Settings";
import { useAiStationStore } from "./stores/aiStation";
import { useAuthStore } from "./stores/auth";
import { usePlayerStore } from "./stores/player";
import { useThemeStore } from "./stores/theme";
import { useUiStore } from "./stores/ui";

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: 60_000,
      retry: 1,
    },
  },
});

function CurrentPage() {
  const page = useUiStore((s) => s.page);
  switch (page) {
    case "discover":
      return <Discover />;
    case "fm":
      return <PrivateFm />;
    case "ai":
      return <AiStation />;
    case "search":
      return <Search />;
    case "playlist":
      return <PlaylistDetail />;
    case "local":
      return <LocalMusic />;
    case "settings":
      return <Settings />;
    case "lyrics":
      return <Lyrics />;
  }
}

export default function App() {
  useEffect(() => {
    const unlisteners: Array<() => void> = [];
    let disposed = false;

    void usePlayerStore.getState().init();
    void useAuthStore.getState().refresh();
    void useAiStationStore.getState().refresh();

    // 主题：读取持久化设置并跟随主机明暗切换
    const disposeTheme = useThemeStore.getState().init();
    unlisteners.push(disposeTheme);

    void onPlayerState((state) => usePlayerStore.setState({ state })).then((unlisten) => {
      if (disposed) unlisten();
      else unlisteners.push(unlisten);
    });

    void onAiStationState((state) => useAiStationStore.getState().setSnapshot(state)).then(
      (unlisten) => {
        if (disposed) unlisten();
        else unlisteners.push(unlisten);
      },
    );

    // 外部唤起：netease:// 协议链接与本地音频文件
    void initDeeplink().then((unlisten) => {
      if (disposed) unlisten();
      else unlisteners.push(unlisten);
    });

    // 托盘菜单动作 → 复用前端 store 的播放控制
    void onTrayAction((action) => {
      const store = usePlayerStore.getState();
      if (action === "toggle_play") void store.togglePlay();
      else if (action === "next") void store.next();
      else if (action === "prev") void store.prev();
    }).then((unlisten) => {
      if (disposed) unlisten();
      else unlisteners.push(unlisten);
    });

    return () => {
      disposed = true;
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, []);

  return (
    <QueryClientProvider client={queryClient}>
      <div className="flex h-full flex-col bg-bg text-text">
        <div className="flex min-h-0 flex-1">
          <Sidebar />
          <main className="min-w-0 flex-1 overflow-y-auto">
            <CurrentPage />
          </main>
        </div>
        <PlayerBar />
        <LoginModal />
        <Toaster />
      </div>
    </QueryClientProvider>
  );
}
