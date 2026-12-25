import { create } from "zustand";
import { tauri, type AiStationSnapshot } from "../api/tauri";

interface AiStationStore {
  snapshot: AiStationSnapshot | null;
  setSnapshot: (snapshot: AiStationSnapshot) => void;
  refresh: () => Promise<void>;
}

export const useAiStationStore = create<AiStationStore>((set, get) => ({
  snapshot: null,
  setSnapshot: (snapshot) => {
    // 命令返回与 ai://state 事件可能乱序到达，忽略版本号更旧的快照
    const current = get().snapshot;
    if (current && snapshot.revision < current.revision) return;
    set({ snapshot });
  },
  async refresh() {
    try {
      const snapshot = await tauri.aiStationSnapshot();
      set({ snapshot });
    } catch (err) {
      console.error("ai_station_snapshot failed:", err);
    }
  },
}));
