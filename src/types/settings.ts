import type { ZhConvertMode } from "./book";
import type { TomatoBridgeMode, TomatoOutputFormat } from "./provider";

export type ThemeId = "paper" | "sepia" | "sage" | "ink";
export type DayThemeId = "paper" | "sepia" | "sage";
export type CloseBehavior = "exit" | "tray";
export type ReadingMode = "scroll" | "paginated-single" | "paginated-dual";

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
  autoScrollSpeed: number;
  autoFlipIntervalSec: number;
  followSystemTheme: boolean;
  dayTheme: DayThemeId;
  nightTheme: ThemeId;
  miniWindowWidth: number;
  miniWindowHeight: number;
  miniWindowOpacity: number;
  miniWindowAlwaysOnTop: boolean;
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
  autoScrollSpeed?: number;
  autoFlipIntervalSec?: number;
  followSystemTheme?: boolean;
  dayTheme?: DayThemeId;
  nightTheme?: ThemeId;
  miniWindowWidth?: number;
  miniWindowHeight?: number;
  miniWindowOpacity?: number;
  miniWindowAlwaysOnTop?: boolean;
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

export interface BackupSummary {
  path: string;
  sizeBytes: number;
  bookCount: number;
  bookmarkCount: number;
  tagCount: number;
  ruleCount: number;
  exportedOrRestoredAt: number;
}
