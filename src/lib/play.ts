import { convertFileSrc } from "@tauri-apps/api/core";
import { tauri, type LocalTrack, type Song, type Track } from "../api/tauri";
import { usePlayerStore } from "../stores/player";

/** 把网易云歌曲转换为播放器队列曲目 */
export function songToTrack(song: Song): Track {
  return {
    id: song.id,
    name: song.name,
    artists: song.artists,
    album: song.album,
    cover_url: song.cover_url || null,
    duration_ms: song.duration_ms,
  };
}

/** 用一组歌曲替换播放队列并从 `startIndex` 开始播放 */
export async function playSongs(songs: Song[], startIndex = 0): Promise<void> {
  if (songs.length === 0) return;
  const tracks = songs.map(songToTrack);
  const state = await tauri.playerPlayQueue(tracks, startIndex);
  usePlayerStore.setState({ state });
}

/** 本地封面路径 → asset 协议 URL（非 Tauri 环境下降级为原路径） */
export function localCoverUrl(coverPath: string | null): string | null {
  if (!coverPath) return null;
  try {
    return convertFileSrc(coverPath);
  } catch {
    return coverPath;
  }
}

/** 把本地扫描曲目转换为播放器队列曲目（携带 local_path 交由 Rust 直接解码） */
export function localTrackToTrack(track: LocalTrack): Track {
  return {
    id: track.id,
    name: track.title,
    artists: track.artist,
    album: track.album,
    cover_url: localCoverUrl(track.cover_path),
    duration_ms: track.duration_ms,
    local_path: track.path,
  };
}

/** 用一组本地曲目替换播放队列并从 `startIndex` 开始播放 */
export async function playLocalTracks(tracks: LocalTrack[], startIndex = 0): Promise<void> {
  if (tracks.length === 0) return;
  const queue = tracks.map(localTrackToTrack);
  const state = await tauri.playerPlayQueue(queue, startIndex);
  usePlayerStore.setState({ state });
}
