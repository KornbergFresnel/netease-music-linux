import { create } from "zustand";
import { tauri, type AiStationSnapshot } from "../api/tauri";

interface AiStationStore {
  snapshot: AiStationSnapshot | null;
  setSnapshot: (snapshot: AiStationSnapshot) => void;
  refresh: () => Promise<void>;
}

export const useAiStationStore = create<AiStationStore>((set) => ({
  snapshot: null,
  setSnapshot: (snapshot) => set({ snapshot }),
  async refresh() {
    try {
      const snapshot = await tauri.aiStationSnapshot();
      set({ snapshot });
    } catch (err) {
      console.error("ai_station_snapshot failed:", err);
    }
  },
}));
