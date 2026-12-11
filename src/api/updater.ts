import { check, type DownloadEvent, type Update } from "@tauri-apps/plugin-updater";

export type { DownloadEvent, Update };

const DEFAULT_CHECK_TIMEOUT_MS = 10_000;

export function checkAppUpdate(timeout = DEFAULT_CHECK_TIMEOUT_MS): Promise<Update | null> {
  return check({ timeout });
}
