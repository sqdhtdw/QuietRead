import { invokeApi } from "./client";
import type { WebDavPresetOption, WebDavSyncSummary } from "@/types";

export const WEBDAV_PRESETS: WebDavPresetOption[] = [
  { label: "123云盘", url: "https://webdav.123pan.cn/webdav" },
  { label: "坚果云", url: "https://dav.jianguoyun.com/dav/" },
];

export function isLoopbackWebDavUrl(raw: string): boolean {
  try {
    const parsed = new URL(raw.trim());
    const host = parsed.hostname.toLowerCase();
    return host === "localhost" || host === "127.0.0.1" || host === "::1" || host === "[::1]";
  } catch {
    return false;
  }
}

export function isWebDavAutoSyncReady(params: {
  webdavEnabled: boolean;
  webdavUrl: string;
  webdavUsername: string;
  webdavPassword: string;
}): boolean {
  if (!params.webdavEnabled) return false;
  const url = params.webdavUrl.trim();
  if (!url.startsWith("http://") && !url.startsWith("https://")) {
    return false;
  }
  try {
    const parsed = new URL(url);
    if (!parsed.hostname) return false;
  } catch {
    return false;
  }
  if (isLoopbackWebDavUrl(url)) {
    return true;
  }
  return params.webdavUsername.trim().length > 0 && params.webdavPassword.length > 0;
}

export function testWebdavConnection(): Promise<string> {
  return invokeApi<string>("test_webdav_connection");
}

export function syncWebdavNow(silent = false): Promise<WebDavSyncSummary> {
  return invokeApi<WebDavSyncSummary>("sync_webdav_now", { silent });
}
