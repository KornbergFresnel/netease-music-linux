import { onDeeplinkOpen, tauri } from "../api/tauri";
import { errorText } from "./format";
import { playLocalTracks, playSongs } from "./play";
import { toast } from "../stores/toast";
import { useUiStore } from "../stores/ui";

type ParsedLink =
  | { kind: "playlist"; id: number }
  | { kind: "song"; id: number }
  | { kind: "fm" };

/** 解析 `netease://playlist/<id>`、`netease://song/<id>`、`netease://playlist?id=...`、`netease://fm` */
export function parseNeteaseLink(raw: string): ParsedLink | null {
  const trimmed = raw.trim();
  if (!/^netease:\/\//i.test(trimmed)) return null;
  let rest = trimmed.replace(/^netease:\/\//i, "");
  let query = "";
  const queryIndex = rest.indexOf("?");
  if (queryIndex >= 0) {
    query = rest.slice(queryIndex + 1);
    rest = rest.slice(0, queryIndex);
  }
  rest = rest.replace(/^\/+|\/+$/g, "");
  const [kindRaw = "", idPart = ""] = rest.split("/");
  const kind = kindRaw.toLowerCase();
  const params = new URLSearchParams(query);
  const idStr = idPart || params.get("id") || "";
  const id = /^\d+$/.test(idStr) ? Number(idStr) : null;
  if (kind === "playlist" && id != null) return { kind: "playlist", id };
  if (kind === "song" && id != null) return { kind: "song", id };
  if (kind === "fm" || kind === "radio") return { kind: "fm" };
  return null;
}

async function handleTarget(target: string): Promise<void> {
  if (/^netease:\/\//i.test(target)) {
    const parsed = parseNeteaseLink(target);
    if (!parsed) {
      toast(`无法识别的链接：${target}`, "error");
      return;
    }
    const ui = useUiStore.getState();
    if (parsed.kind === "playlist") {
      ui.openPlaylist(parsed.id);
      return;
    }
    if (parsed.kind === "fm") {
      ui.setPage("fm");
      return;
    }
    try {
      const songs = await tauri.ncmSongDetail([parsed.id]);
      if (songs.length === 0) {
        toast("未找到该歌曲，可能需要登录或已下架", "error");
        return;
      }
      await playSongs(songs, 0);
    } catch (err) {
      toast(`打开歌曲失败：${errorText(err)}`, "error");
    }
    return;
  }

  // 本地音频文件（文件关联 / 命令行参数）
  try {
    const files = await tauri.localMusicReadFiles([target]);
    await playLocalTracks(files, 0);
    toast(`正在播放本地文件：${files[0]?.title ?? ""}`, "success");
  } catch (err) {
    toast(`打开本地文件失败：${errorText(err)}`, "error");
  }
}

/** 初始化外部打开处理：监听事件并在启动时消费待处理队列 */
export async function initDeeplink(): Promise<() => void> {
  let running = false;
  const flush = async () => {
    if (running) return;
    running = true;
    try {
      const items = await tauri.deeplinkTakePending();
      for (const item of items) {
        await handleTarget(item);
      }
    } catch (err) {
      console.error("deeplink flush failed:", err);
    } finally {
      running = false;
    }
  };
  const unlisten = await onDeeplinkOpen(() => void flush());
  void flush();
  return unlisten;
}
