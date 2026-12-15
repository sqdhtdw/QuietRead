import type { ZhConvertMode } from "./book";
import type { TomatoBridgeMode, TomatoOutputFormat } from "./provider";

export type ThemeId = "paper" | "sepia" | "sage" | "ink";
export type DayThemeId = "paper" | "sepia" | "sage";
export type CloseBehavior = "exit" | "tray";
export type ReadingMode = "scroll" | "paginated-single" | "paginated-dual";
export type PageTurnMode = "scroll" | "slide" | "curl";
export type TtsEngineId = "local" | "edge" | "custom";
export type SettingsTabId = "general" | "sources" | "tts" | "ai" | "sync" | "about";

export interface AppSettings {
  theme: ThemeId;
  fontFamily: string;
  fontSize: number;
  fontWeight: number;
  lineHeight: number;
  paragraphSpacing: number;
  firstLineIndent: number;
  contentWidth: number;
  pagePaddingX: number;
  zhConvert: ZhConvertMode;
  fixLineBreaks: boolean;
  readingMode: ReadingMode;
  pageTurnMode: PageTurnMode;
  autoScrollSpeed: number;
  autoFlipIntervalSec: number;
  followSystemTheme: boolean;
  dayTheme: DayThemeId;
  nightTheme: ThemeId;
  miniWindowWidth: number;
  miniWindowHeight: number;
  miniWindowOpacity: number;
  miniWindowAlwaysOnTop: boolean;
  miniAutoFade: boolean;
  miniIdleOpacity: number;
  miniStealthCodeMode: boolean;
  windowOpacity: number;
  alwaysOnTop: boolean;
  closeBehavior: CloseBehavior;
  bossKeyEnabled: boolean;
  bossKeyShortcut: string;
  autoRestoreLastBook: boolean;
  lastBookId: string | null;
  ignoredUpdateVersion: string;
  watchFolderEnabled: boolean;
  watchFolderPath: string;
  tomatoBridgeMode: TomatoBridgeMode;
  tomatoExePath: string;
  tomatoServerUrl: string;
  tomatoPassword: string;
  tomatoOutputFormat: TomatoOutputFormat;
  opdsBaseUrl: string;
  opdsUsername: string;
  opdsPassword: string;
  ttsEngine: TtsEngineId;
  ttsEdgeVoice: string;
  ttsCustomUrl: string;
  ttsCustomKey: string;
  ttsCustomModel: string;
  ttsCustomVoice: string;
  aiBaseUrl: string;
  aiApiKey: string;
  aiModel: string;
  aiSystemPrompt: string;
  webdavEnabled: boolean;
  webdavUrl: string;
  webdavUsername: string;
  webdavPassword: string;
  webdavSyncBooks: boolean;
  webdavLastSyncAt: number;
  shelfGroups: string[];
}

export interface AppSettingsPatch {
  theme?: ThemeId;
  fontFamily?: string;
  fontSize?: number;
  fontWeight?: number;
  lineHeight?: number;
  paragraphSpacing?: number;
  firstLineIndent?: number;
  contentWidth?: number;
  pagePaddingX?: number;
  zhConvert?: ZhConvertMode;
  fixLineBreaks?: boolean;
  readingMode?: ReadingMode;
  pageTurnMode?: PageTurnMode;
  autoScrollSpeed?: number;
  autoFlipIntervalSec?: number;
  followSystemTheme?: boolean;
  dayTheme?: DayThemeId;
  nightTheme?: ThemeId;
  miniWindowWidth?: number;
  miniWindowHeight?: number;
  miniWindowOpacity?: number;
  miniWindowAlwaysOnTop?: boolean;
  miniAutoFade?: boolean;
  miniIdleOpacity?: number;
  miniStealthCodeMode?: boolean;
  windowOpacity?: number;
  alwaysOnTop?: boolean;
  closeBehavior?: CloseBehavior;
  bossKeyEnabled?: boolean;
  bossKeyShortcut?: string;
  autoRestoreLastBook?: boolean;
  lastBookId?: string | null;
  ignoredUpdateVersion?: string;
  watchFolderEnabled?: boolean;
  watchFolderPath?: string;
  tomatoBridgeMode?: TomatoBridgeMode;
  tomatoExePath?: string;
  tomatoServerUrl?: string;
  tomatoPassword?: string;
  tomatoOutputFormat?: TomatoOutputFormat;
  opdsBaseUrl?: string;
  opdsUsername?: string;
  opdsPassword?: string;
  ttsEngine?: TtsEngineId;
  ttsEdgeVoice?: string;
  ttsCustomUrl?: string;
  ttsCustomKey?: string;
  ttsCustomModel?: string;
  ttsCustomVoice?: string;
  aiBaseUrl?: string;
  aiApiKey?: string;
  aiModel?: string;
  aiSystemPrompt?: string;
  webdavEnabled?: boolean;
  webdavUrl?: string;
  webdavUsername?: string;
  webdavPassword?: string;
  webdavSyncBooks?: boolean;
  webdavLastSyncAt?: number;
  shelfGroups?: string[];
}

export interface SystemFont {
  family: string;
  recommended: boolean;
}

export interface AppInfo {
  version: string;
  dataDir: string;
  dbSizeBytes: number;
  cacheSizeBytes: number;
}

export interface RedundantCacheScanResult {
  orphanCoverCount: number;
  orphanCoverBytes: number;
  redundantCacheCount: number;
  redundantCacheBytes: number;
  totalReclaimableBytes: number;
  skippedRecentCount: number;
}

export interface RedundantCacheCleanResult {
  removedCoverCount: number;
  removedCacheCount: number;
  freedBytes: number;
  failedCount: number;
}

export interface BackupSummary {
  path: string;
  sizeBytes: number;
  bookCount: number;
  bookmarkCount: number;
  tagCount: number;
  ruleCount: number;
  exportedOrRestoredAt: number;
}
