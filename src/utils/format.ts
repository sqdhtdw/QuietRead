export function formatPercent(ratio: number): string {
  const safe = Number.isFinite(ratio) ? Math.min(1, Math.max(0, ratio)) : 0;
  const pct = safe * 100;
  if (pct === 0) return "0%";
  if (pct >= 99.95) return "100%";
  return pct < 10 ? `${pct.toFixed(1)}%` : `${Math.round(pct)}%`;
}

export function formatCharCount(count: number): string {
  if (!Number.isFinite(count) || count <= 0) return "0 字";
  if (count < 10000) return `${count} 字`;
  return `${(count / 10000).toFixed(1)} 万字`;
}

export function formatFileSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function formatRelativeTime(timestampMs: number | null): string {
  if (!timestampMs) return "尚未阅读";
  const diff = Date.now() - timestampMs;
  if (diff < 60_000) return "刚刚";
  if (diff < 3_600_000) return `${Math.floor(diff / 60_000)} 分钟前`;
  if (diff < 86_400_000) return `${Math.floor(diff / 3_600_000)} 小时前`;
  const days = Math.floor(diff / 86_400_000);
  if (days < 7) return `${days} 天前`;
  const d = new Date(timestampMs);
  const year = d.getFullYear();
  const month = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return year === new Date().getFullYear() ? `${month}-${day}` : `${year}-${month}-${day}`;
}

export function formatDateTime(timestampMs: number | null | undefined): string {
  if (!timestampMs || !Number.isFinite(timestampMs) || timestampMs <= 0) {
    return "尚未同步";
  }
  const d = new Date(timestampMs);
  const year = d.getFullYear();
  const month = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  const hours = String(d.getHours()).padStart(2, "0");
  const minutes = String(d.getMinutes()).padStart(2, "0");
  const seconds = String(d.getSeconds()).padStart(2, "0");
  return `${year}-${month}-${day} ${hours}:${minutes}:${seconds}`;
}

export function coverToneIndex(title: string): number {
  let hash = 2166136261;
  for (let i = 0; i < title.length; i += 1) {
    hash ^= title.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return Math.abs(hash) % 6;
}

export function isSupportedBookPath(path: string): boolean {
  const lower = path.toLowerCase();
  return lower.endsWith(".txt") || lower.endsWith(".epub");
}

export function statusLabel(status: "unread" | "reading" | "finished"): string {
  switch (status) {
    case "reading":
      return "在读";
    case "finished":
      return "已读";
    default:
      return "未读";
  }
}
