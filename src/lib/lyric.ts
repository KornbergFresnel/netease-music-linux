/**
 * LRC 歌词解析与定位工具（应用内歌词页与桌面歌词窗口共用）。
 *
 * 支持：
 * - `[mm:ss]` / `[mm:ss.xx]` / `[mm:ss.xxx]` 时间标签，同一行可含多个时间标签
 * - 翻译歌词（tlyric）按时间就近（±100ms）合并到原文行
 * - 过滤空文本行、元数据标签（[ti:] / [ar:] 等）
 */

export interface LyricLine {
  timeMs: number;
  text: string;
  translation?: string;
}

const TIME_TAG = /\[(\d{1,3}):(\d{1,2})(?:[.:](\d{1,3}))?\]/g;

function parseRaw(lrc: string): Array<{ timeMs: number; text: string }> {
  const out: Array<{ timeMs: number; text: string }> = [];
  for (const rawLine of lrc.split(/\r?\n/)) {
    TIME_TAG.lastIndex = 0;
    const times: number[] = [];
    let match: RegExpExecArray | null;
    let lastEnd = 0;
    while ((match = TIME_TAG.exec(rawLine))) {
      // 只接受位于行首的连续时间标签，避免误解析正文中的方括号
      if (match.index !== lastEnd) break;
      const minutes = Number(match[1]);
      const seconds = Number(match[2]);
      const frac = match[3] ? Number(match[3].padEnd(3, "0")) : 0;
      times.push(minutes * 60_000 + seconds * 1000 + frac);
      lastEnd = TIME_TAG.lastIndex;
    }
    if (times.length === 0) continue;
    const text = rawLine.slice(lastEnd).trim();
    if (!text) continue;
    for (const timeMs of times) out.push({ timeMs, text });
  }
  return out;
}

export function parseLrc(lrc: string, translation?: string): LyricLine[] {
  const sorted = parseRaw(lrc).sort((a, b) => a.timeMs - b.timeMs);
  const lines: LyricLine[] = [];
  for (const line of sorted) {
    const prev = lines[lines.length - 1];
    if (prev && prev.timeMs === line.timeMs && prev.text === line.text) continue;
    lines.push({ timeMs: line.timeMs, text: line.text });
  }

  if (translation && translation.trim()) {
    const trans = parseRaw(translation).sort((a, b) => a.timeMs - b.timeMs);
    let j = 0;
    for (const line of lines) {
      while (j < trans.length && trans[j].timeMs < line.timeMs - 100) j++;
      if (j < trans.length && Math.abs(trans[j].timeMs - line.timeMs) <= 100) {
        line.translation = trans[j].text;
      }
    }
  }
  return lines;
}

/** 二分查找当前应高亮的行；早于第一行时返回 -1。 */
export function findCurrentLineIndex(lines: LyricLine[], positionMs: number): number {
  let lo = 0;
  let hi = lines.length - 1;
  let ans = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (lines[mid].timeMs <= positionMs) {
      ans = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return ans;
}
