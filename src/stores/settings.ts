import { computed, reactive, ref } from "vue";
import { formatApiError } from "@/api/client";
import {
  getAppSettings,
  listSystemFonts,
  resetReaderSettings,
  setWindowOpacity,
  updateAppSettings,
} from "@/api/system";
import { DEFAULT_AI_SYSTEM_PROMPT } from "@/types/ai";
import type {
  AppSettings,
  AppSettingsPatch,
  PageTurnMode,
  ReadingMode,
  SystemFont,
  ThemeId,
} from "@/types";
import { isIosPlatform } from "@/utils/platform";
import { toastStore } from "./toast";

function getPlatformDefaultPageTurnMode(): PageTurnMode {
  return isIosPlatform() ? "curl" : "scroll";
}

function getPlatformDefaultReadingMode(): ReadingMode {
  return isIosPlatform() ? "paginated-single" : "scroll";
}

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
  readingMode: getPlatformDefaultReadingMode(),
  pageTurnMode: getPlatformDefaultPageTurnMode(),
  autoScrollSpeed: 48,
  autoFlipIntervalSec: 8,
  followSystemTheme: false,
  dayTheme: "paper",
  nightTheme: "ink",
  miniWindowWidth: 420,
  miniWindowHeight: 260,
  miniWindowOpacity: 90,
  miniWindowAlwaysOnTop: true,
  miniAutoFade: false,
  miniIdleOpacity: 0.25,
  miniStealthCodeMode: false,
  windowOpacity: 1.0,
  alwaysOnTop: false,
  closeBehavior: "exit",
  bossKeyEnabled: false,
  bossKeyShortcut: "Alt+Q",
  autoRestoreLastBook: false,
  lastBookId: null,
  ignoredUpdateVersion: "",
  watchFolderEnabled: false,
  watchFolderPath: "",
  tomatoBridgeMode: "managed",
  tomatoExePath: "",
  tomatoServerUrl: "http://127.0.0.1:18423",
  tomatoPassword: "",
  tomatoOutputFormat: "epub",
  opdsBaseUrl: "",
  opdsUsername: "",
  opdsPassword: "",
  ttsEngine: "local",
  ttsEdgeVoice: "zh-CN-XiaoxiaoNeural",
  ttsCustomUrl: "",
  ttsCustomKey: "",
  ttsCustomModel: "",
  ttsCustomVoice: "",
  aiBaseUrl: "",
  aiApiKey: "",
  aiModel: "",
  aiSystemPrompt: DEFAULT_AI_SYSTEM_PROMPT,
  webdavEnabled: false,
  webdavUrl: "",
  webdavUsername: "",
  webdavPassword: "",
  webdavSyncBooks: false,
  webdavLastSyncAt: 0,
  shelfGroups: [],
};

const systemPrefersDark = ref(
  typeof window !== "undefined" && typeof window.matchMedia === "function"
    ? window.matchMedia("(prefers-color-scheme: dark)").matches
    : false,
);
let themeMediaQuery: MediaQueryList | null = null;
let themeMediaBound = false;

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
  const trimmed = typeof family === "string" ? family.trim() : "";
  if (!trimmed) {
    return "var(--font-reader-default)";
  }
  const escaped = trimmed.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
  return `"${escaped}", var(--font-reader-default)`;
}

function normalizeReadingPatch(current: AppSettings, changes: AppSettingsPatch): AppSettingsPatch {
  const next: AppSettingsPatch = { ...changes };
  if (changes.pageTurnMode !== undefined && changes.readingMode === undefined) {
    if (changes.pageTurnMode === "scroll") {
      next.readingMode = "scroll";
    } else if (current.readingMode === "scroll") {
      next.readingMode = "paginated-single";
    }
  } else if (changes.readingMode !== undefined && changes.pageTurnMode === undefined) {
    if (changes.readingMode === "scroll") {
      next.pageTurnMode = "scroll";
    } else if (current.pageTurnMode === "scroll") {
      next.pageTurnMode = isIosPlatform() ? "curl" : "slide";
    }
  }
  return next;
}

function mergeDefinedSettings(target: AppSettings, incoming: Partial<AppSettings> | null | undefined) {
  if (!incoming || typeof incoming !== "object") {
    return;
  }
  const record = target as unknown as Record<string, unknown>;
  for (const [key, value] of Object.entries(incoming)) {
    if (value !== undefined && (value !== null || key === "lastBookId")) {
      record[key] = value;
    }
  }
  // 兼容旧版或模拟返回缺失 pageTurnMode 字段时根据 readingMode 安全对齐
  if (incoming.pageTurnMode === undefined) {
    if (target.readingMode === "scroll") {
      target.pageTurnMode = "scroll";
    } else if (target.pageTurnMode === "scroll") {
      target.pageTurnMode = isIosPlatform() ? "curl" : "slide";
    }
  } else if (target.pageTurnMode !== "scroll" && target.readingMode === "scroll") {
    target.readingMode = "paginated-single";
  } else if (target.pageTurnMode === "scroll" && target.readingMode !== "scroll") {
    target.readingMode = "scroll";
  }
}

export function resolveEffectiveTheme(settings: AppSettings): ThemeId {
  if (settings.followSystemTheme) {
    return systemPrefersDark.value ? (settings.nightTheme || "ink") : (settings.dayTheme || "paper");
  }
  return settings.theme || "paper";
}

const effectiveTheme = computed<ThemeId>(() => resolveEffectiveTheme(state.data));

function handleSystemThemeChange(event: MediaQueryListEvent) {
  systemPrefersDark.value = event.matches;
  if (state.data.followSystemTheme) {
    applySettingsToDom(state.data);
  }
}

function initSystemThemeListener() {
  if (themeMediaBound || typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return;
  }
  themeMediaQuery = window.matchMedia("(prefers-color-scheme: dark)");
  systemPrefersDark.value = themeMediaQuery.matches;
  themeMediaQuery.addEventListener("change", handleSystemThemeChange);
  themeMediaBound = true;
}

export const THEME_META_COLORS: Record<
  ThemeId,
  { page: string; reader: string; scheme: "light" | "dark" }
> = {
  paper: { page: "#f5f5f7", reader: "#fbfbfa", scheme: "light" },
  sepia: { page: "#f4ecd8", reader: "#f7f0df", scheme: "light" },
  sage: { page: "#e7efe6", reader: "#edf4ec", scheme: "light" },
  ink: { page: "#141415", reader: "#161618", scheme: "dark" },
};

/** 同步 <meta name="theme-color"> 与根元素 color-scheme，防止冷启动/切章/安全区露出异色边 */
export function syncThemeMetaColor(theme: ThemeId, inReader?: boolean) {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  const readerActive = inReader ?? root.classList.contains("is-reader-active");
  const entry = THEME_META_COLORS[theme] ?? THEME_META_COLORS.paper;
  const color = readerActive ? entry.reader : entry.page;
  root.style.colorScheme = entry.scheme;

  let meta = document.querySelector<HTMLMetaElement>('meta[name="theme-color"]');
  if (!meta && document.head) {
    meta = document.createElement("meta");
    meta.name = "theme-color";
    document.head.appendChild(meta);
  }
  if (meta && meta.content !== color) {
    meta.content = color;
  }
}

export function applySettingsToDom(settings: AppSettings) {
  const root = document.documentElement;
  const theme = resolveEffectiveTheme(settings);
  root.setAttribute("data-theme", theme);
  syncThemeMetaColor(theme);
  root.classList.toggle("is-window-translucent", (settings.windowOpacity ?? 1) < 0.999);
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
    mergeDefinedSettings(state.data, loaded);
    lastSaved = { ...state.data };
  } catch (err) {
    toastStore.error(formatApiError(err, "读取配置失败，已使用默认外观"));
  } finally {
    try {
      applySettingsToDom(state.data);
    } catch {
      // 忽略异常配置导致的样式同步失败
    }
    state.loaded = true;
  }
}

/** 仅更新前端响应式状态与 CSS 变量预览，不触发 IPC 与 SQLite 写入 */
function preview(changes: AppSettingsPatch) {
  Object.assign(state.data, changes);
  applySettingsToDom(state.data);
}

async function patch(changes: AppSettingsPatch, silent = false) {
  const normalized = normalizeReadingPatch(state.data, changes);
  Object.assign(state.data, normalized);
  applySettingsToDom(state.data);
  try {
    const saved = await updateAppSettings(normalized);
    mergeDefinedSettings(state.data, saved);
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
    applySettingsToDom(state.data);
  } catch (err) {
    state.data.windowOpacity = lastSaved.windowOpacity;
    applySettingsToDom(state.data);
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
  lastSaved.alwaysOnTop = value;
}

function syncMiniWindowSize(width: number, height: number) {
  state.data.miniWindowWidth = width;
  state.data.miniWindowHeight = height;
  lastSaved.miniWindowWidth = width;
  lastSaved.miniWindowHeight = height;
}

function syncWebDavLastSyncAt(timestampMs: number) {
  const safe = Number.isFinite(timestampMs) ? Math.max(0, Math.round(timestampMs)) : 0;
  state.data.webdavLastSyncAt = safe;
  lastSaved.webdavLastSyncAt = safe;
}

function selectManualTheme(theme: ThemeId) {
  return patch({ theme, followSystemTheme: false });
}

function setPageTurnMode(mode: PageTurnMode) {
  if (state.data.pageTurnMode === mode) return Promise.resolve(state.data);
  return patch({ pageTurnMode: mode });
}

export const settingsStore = {
  state,
  effectiveTheme,
  systemPrefersDark,
  initSystemThemeListener,
  load,
  preview,
  patch,
  selectManualTheme,
  setPageTurnMode,
  applyOpacity,
  resetReader,
  ensureFontsLoaded,
  syncAlwaysOnTop,
  syncMiniWindowSize,
  syncWebDavLastSyncAt,
};
