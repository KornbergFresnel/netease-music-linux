import { create } from "zustand";

export type PageKey =
  | "discover"
  | "fm"
  | "ai"
  | "search"
  | "playlist"
  | "local"
  | "settings"
  | "lyrics";

interface UiStore {
  page: PageKey;
  /** 当前打开的歌单 / 榜单 ID；为 null 时「歌单」页展示我的歌单列表 */
  selectedPlaylistId: number | null;
  /** 从歌词页返回时回到的页面 */
  lyricsReturn: PageKey;
  setPage: (page: PageKey) => void;
  /** 打开某个歌单或榜单详情页 */
  openPlaylist: (id: number) => void;
  /** 进入「歌单」页并显示我的歌单列表 */
  goToPlaylists: () => void;
  /** 打开沉浸歌词页（记录返回目标） */
  openLyrics: () => void;
  /** 关闭歌词页并返回之前的页面 */
  closeLyrics: () => void;
}

export const useUiStore = create<UiStore>((set) => ({
  page: "discover",
  selectedPlaylistId: null,
  lyricsReturn: "discover",
  setPage: (page) =>
    set((state) => ({
      page,
      lyricsReturn:
        page === "lyrics" && state.page !== "lyrics" ? state.page : state.lyricsReturn,
    })),
  openPlaylist: (id) => set({ page: "playlist", selectedPlaylistId: id }),
  goToPlaylists: () => set({ page: "playlist", selectedPlaylistId: null }),
  openLyrics: () =>
    set((state) => ({
      page: "lyrics",
      lyricsReturn: state.page === "lyrics" ? state.lyricsReturn : state.page,
    })),
  closeLyrics: () => set((state) => ({ page: state.lyricsReturn })),
}));
