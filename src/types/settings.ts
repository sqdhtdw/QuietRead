import type { ZhConvertMode } from "./book";

export type ThemeId = "paper" | "sepia" | "sage" | "ink";
export type CloseBehavior = "exit" | "tray";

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
  windowOpacity: number;
  alwaysOnTop: boolean;
  closeBehavior: CloseBehavior;
  bossKeyEnabled: boolean;
  bossKeyShortcut: string;
  autoRestoreLastBook: boolean;
  lastBookId: string | null;
  ignoredUpdateVersion: string;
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
  windowOpacity?: number;
  alwaysOnTop?: boolean;
  closeBehavior?: CloseBehavior;
  bossKeyEnabled?: boolean;
  bossKeyShortcut?: string;
  autoRestoreLastBook?: boolean;
  lastBookId?: string | null;
  ignoredUpdateVersion?: string;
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
