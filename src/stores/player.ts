import { create } from "zustand";
import * as api from "../api/tauri";

interface PlayerStore {
  state: api.PlayerState | null;
  init: () => Promise<void>;
  togglePlay: () => Promise<void>;
  next: () => Promise<void>;
  prev: () => Promise<void>;
  seek: (positionMs: number) => Promise<void>;
  setVolume: (volume: number) => Promise<void>;
  toggleShuffle: () => Promise<void>;
  cycleRepeat: () => Promise<void>;
}

export const usePlayerStore = create<PlayerStore>((set) => ({
  state: null,
  async init() {
    const state = await api.tauri.playerGetState();
    set({ state });
  },
  async togglePlay() {
    set({ state: await api.tauri.playerTogglePlay() });
  },
  async next() {
    set({ state: await api.tauri.playerNext() });
  },
  async prev() {
    set({ state: await api.tauri.playerPrev() });
  },
  async seek(positionMs) {
    set({ state: await api.tauri.playerSeek(positionMs) });
  },
  async setVolume(volume) {
    set({ state: await api.tauri.playerSetVolume(volume) });
  },
  async toggleShuffle() {
    set({ state: await api.tauri.playerToggleShuffle() });
  },
  async cycleRepeat() {
    set({ state: await api.tauri.playerCycleRepeat() });
  },
}));
