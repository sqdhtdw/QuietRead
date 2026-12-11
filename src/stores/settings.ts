import { reactive } from "vue";
import { formatApiError } from "@/api/client";
import {
  getAppSettings,
  listSystemFonts,
  resetReaderSettings,
  setWindowOpacity,
  updateAppSettings,
} from "@/api/system";
import type { AppSettings, AppSettingsPatch, SystemFont } from "@/types";
import { toastStore } from "./toast";

const DEFAULT_SETTINGS: AppSettings = {
  theme: "paper",
  fontFamily: "",
  fontSize: 19,
  fontWeight: 400,
  lineHeight: 1.85,
  paragraphSpacing: 14,
  firstLineIndent: 2,
  contentWidth: 760,
  pagePaddingX: 48,
  zhConvert: "none",
  fixLineBreaks: false,
  windowOpacity: 1.0,
  alwaysOnTop: false,
  closeBehavior: "exit",
  bossKeyEnabled: false,
  bossKeyShortcut: "Alt+Q",
  autoRestoreLastBook: false,
  lastBookId: null,
  ignoredUpdateVersion: "",
};

const state = reactive<{
  data: AppSettings;
  loaded: boolean;
  fonts: SystemFont[];
  fontsLoaded: boolean;
  fontsLoading: boolean;
}>({
  data: { ...DEFAULT_SETTINGS },
  loaded: false,
  fonts: [],
  fontsLoaded: false,
  fontsLoading: false,
});

function formatFontFamily(family: string): string {
  const trimmed = family.trim();
  if (!trimmed) {
    return "var(--font-reader-default)";
  }
  const escaped = trimmed.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
  return `"${escaped}", var(--font-reader-default)`;
}

export function applySettingsToDom(settings: AppSettings) {
  const root = document.documentElement;
  root.setAttribute("data-theme", settings.theme || "paper");
  root.style.setProperty("--reader-font-family", formatFontFamily(settings.fontFamily));
  root.style.setProperty("--reader-font-size", `${settings.fontSize}px`);
  root.style.setProperty("--reader-font-weight", String(settings.fontWeight));
  root.style.setProperty("--reader-line-height", String(settings.lineHeight));
  root.style.setProperty("--reader-paragraph-spacing", `${settings.paragraphSpacing}px`);
  root.style.setProperty("--reader-first-line-indent", `${settings.firstLineIndent}em`);
  root.style.setProperty("--reader-content-width", `${settings.contentWidth}px`);
  root.style.setProperty("--reader-page-padding-x", `${settings.pagePaddingX}px`);
}

let lastSaved: AppSettings = { ...DEFAULT_SETTINGS };

async function load() {
  try {
    const loaded = await getAppSettings();
    Object.assign(state.data, loaded);
    lastSaved = { ...state.data };
  } catch (err) {
    toastStore.error(formatApiError(err, "读取配置失败，已使用默认外观"));
  } finally {
    applySettingsToDom(state.data);
    state.loaded = true;
  }
}

/** 仅更新前端响应式状态与 CSS 变量预览，不触发 IPC 与 SQLite 写入 */
function preview(changes: AppSettingsPatch) {
  Object.assign(state.data, changes);
  applySettingsToDom(state.data);
}

async function patch(changes: AppSettingsPatch, silent = false) {
  Object.assign(state.data, changes);
  applySettingsToDom(state.data);
  try {
    const saved = await updateAppSettings(changes);
    Object.assign(state.data, saved);
    lastSaved = { ...state.data };
    applySettingsToDom(state.data);
    return saved;
  } catch (err) {
    Object.assign(state.data, lastSaved);
    applySettingsToDom(state.data);
    if (!silent) {
      toastStore.error(formatApiError(err, "保存设置失败"));
    }
    return null;
  }
}

async function applyOpacity(value: number) {
  try {
    const applied = await setWindowOpacity(value);
    state.data.windowOpacity = applied;
    lastSaved.windowOpacity = applied;
  } catch (err) {
    state.data.windowOpacity = lastSaved.windowOpacity;
    toastStore.error(formatApiError(err, "调整窗口透明度失败"));
  }
}

async function resetReader() {
  try {
    const saved = await resetReaderSettings();
    Object.assign(state.data, saved);
    lastSaved = { ...state.data };
    applySettingsToDom(state.data);
    toastStore.success("已恢复默认排版设置");
  } catch (err) {
    toastStore.error(formatApiError(err, "重置排版设置失败"));
  }
}

async function ensureFontsLoaded() {
  if (state.fontsLoaded || state.fontsLoading) return;
  state.fontsLoading = true;
  try {
    state.fonts = await listSystemFonts();
    state.fontsLoaded = true;
  } catch (err) {
    toastStore.error(formatApiError(err, "读取系统字体失败"));
  } finally {
    state.fontsLoading = false;
  }
}

function syncAlwaysOnTop(value: boolean) {
  state.data.alwaysOnTop = value;
}

export const settingsStore = {
  state,
  load,
  preview,
  patch,
  applyOpacity,
  resetReader,
  ensureFontsLoaded,
  syncAlwaysOnTop,
};
