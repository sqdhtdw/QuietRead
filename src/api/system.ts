import { invokeApi } from "./client";
import type {
  AppInfo,
  AppSettings,
  AppSettingsPatch,
  BackupSummary,
  RedundantCacheCleanResult,
  RedundantCacheScanResult,
  SystemFont,
} from "@/types";

export function getAppSettings(): Promise<AppSettings> {
  return invokeApi<AppSettings>("get_app_settings");
}

export function updateAppSettings(patch: AppSettingsPatch): Promise<AppSettings> {
  return invokeApi<AppSettings>("update_app_settings", { patch });
}

export function resetReaderSettings(): Promise<AppSettings> {
  return invokeApi<AppSettings>("reset_reader_settings");
}

export function listSystemFonts(): Promise<SystemFont[]> {
  return invokeApi<SystemFont[]>("list_system_fonts");
}

export function setWindowOpacity(opacity: number): Promise<number> {
  return invokeApi<number>("set_window_opacity", { opacity });
}

export function setMiniWindowMode(enabled: boolean): Promise<boolean> {
  return invokeApi<boolean>("set_mini_window_mode", { enabled });
}

export function setMiniWindowFadeState(faded: boolean): Promise<number> {
  return invokeApi<number>("set_mini_window_fade_state", { faded });
}

export function setBossKey(enabled: boolean, shortcut: string): Promise<void> {
  return invokeApi<void>("set_boss_key", { enabled, shortcut });
}

export function getAppInfo(): Promise<AppInfo> {
  return invokeApi<AppInfo>("get_app_info");
}

export function scanRedundantCache(): Promise<RedundantCacheScanResult> {
  return invokeApi<RedundantCacheScanResult>("scan_redundant_cache");
}

export function cleanRedundantCache(): Promise<RedundantCacheCleanResult> {
  return invokeApi<RedundantCacheCleanResult>("clean_redundant_cache");
}

export function openDataDir(): Promise<void> {
  return invokeApi<void>("open_data_dir");
}

export function exportBackup(destPath: string): Promise<BackupSummary> {
  return invokeApi<BackupSummary>("export_backup", { destPath });
}

export function importBackup(srcPath: string): Promise<BackupSummary> {
  return invokeApi<BackupSummary>("import_backup", { srcPath });
}

export function restartApp(): Promise<void> {
  return invokeApi<void>("restart_app");
}
