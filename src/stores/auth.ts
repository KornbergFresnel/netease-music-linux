import { create } from "zustand";
import { tauri, type SessionInfo } from "../api/tauri";

const LOGGED_OUT: SessionInfo = { logged_in: false, user: null, storage: null };

interface AuthStore {
  session: SessionInfo | null;
  loading: boolean;
  loginOpen: boolean;
  /** 向 Rust 侧查询当前会话（必要时会校验 Cookie） */
  refresh: () => Promise<void>;
  logout: () => Promise<void>;
  openLogin: () => void;
  closeLogin: () => void;
}

export const useAuthStore = create<AuthStore>((set) => ({
  session: null,
  loading: false,
  loginOpen: false,

  async refresh() {
    set({ loading: true });
    try {
      const session = await tauri.ncmSessionInfo();
      set({ session });
    } catch (err) {
      console.error("ncm_session_info failed:", err);
      set({ session: LOGGED_OUT });
    } finally {
      set({ loading: false });
    }
  },

  async logout() {
    try {
      await tauri.ncmLogout();
    } catch (err) {
      console.error("ncm_logout failed:", err);
    } finally {
      set({ session: LOGGED_OUT });
    }
  },

  openLogin: () => set({ loginOpen: true }),
  closeLogin: () => set({ loginOpen: false }),
}));
