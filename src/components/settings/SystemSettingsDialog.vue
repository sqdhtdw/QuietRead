<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { confirm, open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import {
  ChevronDown,
  ChevronRight,
  Copy,
  Download,
  FolderOpen,
  RefreshCw,
  Upload,
  X,
} from "lucide-vue-next";
import { AI_PROVIDER_PRESETS, testAiConnection, type AiPresetOption } from "@/api/ai";
import { formatApiError } from "@/api/client";
import { scanWatchFolder } from "@/api/provider";
import { exportBackup, getAppInfo, importBackup, setBossKey } from "@/api/system";
import { DEFAULT_EDGE_VOICES } from "@/api/tts";
import {
  WEBDAV_PRESETS,
  syncWebdavNow,
  testWebdavConnection,
} from "@/api/webdav";
import { providerStore } from "@/stores/provider";
import { settingsStore } from "@/stores/settings";
import { toastStore } from "@/stores/toast";
import { updaterStore } from "@/stores/updater";
import {
  ApiError,
  DEFAULT_AI_SYSTEM_PROMPT,
  type AppInfo,
  type CloseBehavior,
  type DayThemeId,
  type TomatoBridgeMode,
  type TomatoOutputFormat,
  type TtsEngineId,
  type WebDavPresetOption,
} from "@/types";
import { formatDateTime, formatFileSize } from "@/utils/format";

const BOSS_KEY_PRESETS = ["Alt+Q", "Ctrl+Shift+H"] as const;
const DAY_THEMES: { value: DayThemeId; label: string }[] = [
  { value: "paper", label: "素白" },
  { value: "sepia", label: "羊皮" },
  { value: "sage", label: "护眼" },
];
const TTS_ENGINES: { value: TtsEngineId; label: string }[] = [
  { value: "local", label: "本地离线" },
  { value: "edge", label: "微软在线" },
  { value: "custom", label: "自定义接口" },
];

const props = defineProps<{
  open: boolean;
}>();

const emit = defineEmits<{
  close: [];
  restored: [];
}>();

const s = settingsStore.state;
const u = updaterStore.state;
const appInfo = ref<AppInfo | null>(null);
const infoLoading = ref(false);

const bossEnabled = ref(false);
const bossShortcut = ref("Alt+Q");
const recordingKey = ref(false);
const bossSaving = ref(false);
const bossError = ref<string | null>(null);

const backupBusy = ref(false);
const scanBusy = ref(false);
const watchNotice = ref<string | null>(null);
const watchNoticeError = ref(false);

const serverUrlDraft = ref("http://127.0.0.1:18423");
const passwordDraft = ref("");
const bridgeTesting = ref(false);
const bridgeNotice = ref<string | null>(null);
const bridgeNoticeError = ref(false);

const opdsUrlDraft = ref("");
const opdsUsernameDraft = ref("");
const opdsPasswordDraft = ref("");
const opdsTesting = ref(false);
const opdsNotice = ref<string | null>(null);
const opdsNoticeError = ref(false);

const ttsCustomUrlDraft = ref("");
const ttsCustomKeyDraft = ref("");
const ttsCustomModelDraft = ref("");
const ttsCustomVoiceDraft = ref("");
const ttsNotice = ref<string | null>(null);

const aiBaseUrlDraft = ref("");
const aiApiKeyDraft = ref("");
const aiModelDraft = ref("");
const aiSystemPromptDraft = ref(DEFAULT_AI_SYSTEM_PROMPT);
const aiPromptExpanded = ref(false);
const aiTesting = ref(false);
const aiNotice = ref<string | null>(null);
const aiNoticeError = ref(false);

const webdavUrlDraft = ref("");
const webdavUsernameDraft = ref("");
const webdavPasswordDraft = ref("");
const webdavTesting = ref(false);
const webdavSyncing = ref(false);
const webdavNotice = ref<string | null>(null);
const webdavNoticeError = ref(false);

let opacityTimer: number | null = null;
let pendingOpacity: number | null = null;

function todayStamp(): string {
  const now = new Date();
  const y = now.getFullYear();
  const m = String(now.getMonth() + 1).padStart(2, "0");
  const d = String(now.getDate()).padStart(2, "0");
  return `${y}${m}${d}`;
}

async function loadInfo() {
  infoLoading.value = true;
  try {
    appInfo.value = await getAppInfo();
  } catch (err) {
    toastStore.error(formatApiError(err, "获取存储信息失败"));
  } finally {
    infoLoading.value = false;
  }
}

function syncBossDraftFromStore() {
  bossEnabled.value = s.data.bossKeyEnabled;
  bossShortcut.value = s.data.bossKeyShortcut || "Alt+Q";
  bossError.value = null;
}

function syncBridgeDraftFromStore() {
  serverUrlDraft.value = s.data.tomatoServerUrl || "http://127.0.0.1:18423";
  passwordDraft.value = s.data.tomatoPassword || "";
  opdsUrlDraft.value = s.data.opdsBaseUrl || "";
  opdsUsernameDraft.value = s.data.opdsUsername || "";
  opdsPasswordDraft.value = s.data.opdsPassword || "";
  ttsCustomUrlDraft.value = s.data.ttsCustomUrl || "";
  ttsCustomKeyDraft.value = s.data.ttsCustomKey || "";
  ttsCustomModelDraft.value = s.data.ttsCustomModel || "";
  ttsCustomVoiceDraft.value = s.data.ttsCustomVoice || "";
  aiBaseUrlDraft.value = s.data.aiBaseUrl || "";
  aiApiKeyDraft.value = s.data.aiApiKey || "";
  aiModelDraft.value = s.data.aiModel || "";
  aiSystemPromptDraft.value = s.data.aiSystemPrompt || DEFAULT_AI_SYSTEM_PROMPT;
  webdavUrlDraft.value = s.data.webdavUrl || "";
  webdavUsernameDraft.value = s.data.webdavUsername || "";
  webdavPasswordDraft.value = s.data.webdavPassword || "";
}

async function pickWatchFolder() {
  try {
    const selected = await openDialog({
      title: "选择自动监听文件夹",
      multiple: false,
      directory: true,
    });
    if (!selected || Array.isArray(selected)) return;
    watchNotice.value = null;
    await settingsStore.patch({ watchFolderPath: selected });
  } catch (err) {
    toastStore.error(formatApiError(err, "选择文件夹失败"));
  }
}

function clearWatchFolder() {
  watchNotice.value = null;
  void settingsStore.patch({ watchFolderPath: "", watchFolderEnabled: false });
}

async function handleScanWatchFolder() {
  if (scanBusy.value) return;
  scanBusy.value = true;
  watchNotice.value = null;
  watchNoticeError.value = false;
  try {
    const res = await scanWatchFolder();
    const parts = [`扫描 ${res.scanned} 个文件`];
    if (res.imported > 0) parts.push(`新增 ${res.imported} 本`);
    if (res.updated > 0) parts.push(`更新 ${res.updated} 本`);
    if (res.skipped > 0) parts.push(`跳过 ${res.skipped} 本`);
    if (res.failed > 0) parts.push(`失败 ${res.failed} 本`);
    watchNotice.value = parts.join("，");
    watchNoticeError.value = res.failed > 0;
  } catch (err) {
    watchNotice.value = formatApiError(err, "扫描监听目录失败");
    watchNoticeError.value = true;
  } finally {
    scanBusy.value = false;
  }
}

function setBridgeMode(mode: TomatoBridgeMode) {
  if (s.data.tomatoBridgeMode === mode) return;
  bridgeNotice.value = null;
  bridgeNoticeError.value = false;
  void settingsStore.patch({ tomatoBridgeMode: mode });
}

function setOutputFormat(format: TomatoOutputFormat) {
  if (s.data.tomatoOutputFormat === format) return;
  void settingsStore.patch({ tomatoOutputFormat: format });
}

async function pickTomatoExe() {
  try {
    const selected = await openDialog({
      title: "选择 Tomato-Novel-Downloader 可执行文件",
      multiple: false,
      directory: false,
      filters: [{ name: "可执行文件", extensions: ["exe"] }],
    });
    if (!selected || Array.isArray(selected)) return;
    bridgeNotice.value = null;
    bridgeNoticeError.value = false;
    await settingsStore.patch({ tomatoExePath: selected });
  } catch (err) {
    toastStore.error(formatApiError(err, "选择可执行文件失败"));
  }
}

function clearTomatoExe() {
  bridgeNotice.value = null;
  bridgeNoticeError.value = false;
  void settingsStore.patch({ tomatoExePath: "" });
}

async function saveExternalBridgeDraft(silent = false): Promise<boolean> {
  const nextUrl = (serverUrlDraft.value.trim().replace(/\/+$/, "") || "http://127.0.0.1:18423");
  const nextPwd = passwordDraft.value;
  if (nextUrl === s.data.tomatoServerUrl && nextPwd === s.data.tomatoPassword) {
    return true;
  }
  const saved = await settingsStore.patch(
    {
      tomatoServerUrl: nextUrl,
      tomatoPassword: nextPwd,
    },
    silent,
  );
  if (saved) {
    syncBridgeDraftFromStore();
    return true;
  }
  return false;
}

async function handleTestBridgeConnection() {
  if (bridgeTesting.value) return;
  bridgeNotice.value = null;
  bridgeNoticeError.value = false;
  if (s.data.tomatoBridgeMode === "external") {
    const ok = await saveExternalBridgeDraft(true);
    if (!ok) {
      bridgeNotice.value = "服务地址需以 http:// 或 https:// 开头";
      bridgeNoticeError.value = true;
      return;
    }
  }
  bridgeTesting.value = true;
  try {
    const status = await providerStore.refreshStatus("tomato");
    if (status) {
      bridgeNotice.value = status.message;
      bridgeNoticeError.value = !status.connected;
    }
  } finally {
    bridgeTesting.value = false;
  }
}

async function saveOpdsDraft(silent = false): Promise<boolean> {
  const nextUrl = opdsUrlDraft.value.trim();
  const nextUser = opdsUsernameDraft.value.trim();
  const nextPass = opdsPasswordDraft.value;
  if (
    nextUrl === s.data.opdsBaseUrl &&
    nextUser === s.data.opdsUsername &&
    nextPass === s.data.opdsPassword
  ) {
    return true;
  }
  const saved = await settingsStore.patch(
    {
      opdsBaseUrl: nextUrl,
      opdsUsername: nextUser,
      opdsPassword: nextPass,
    },
    silent,
  );
  if (saved) {
    opdsUrlDraft.value = saved.opdsBaseUrl;
    opdsUsernameDraft.value = saved.opdsUsername;
    opdsPasswordDraft.value = saved.opdsPassword;
    return true;
  }
  return false;
}

async function handleTestOpdsConnection() {
  if (opdsTesting.value) return;
  opdsNotice.value = null;
  opdsNoticeError.value = false;
  const ok = await saveOpdsDraft(true);
  if (!ok) {
    opdsNotice.value = "OPDS 目录地址需以 http:// 或 https:// 开头";
    opdsNoticeError.value = true;
    return;
  }
  opdsTesting.value = true;
  try {
    const status = await providerStore.refreshStatus("opds");
    if (status) {
      opdsNotice.value = status.message;
      opdsNoticeError.value = !status.connected;
    }
  } finally {
    opdsTesting.value = false;
  }
}

function setTtsEngine(engine: TtsEngineId) {
  ttsNotice.value = null;
  if (s.data.ttsEngine === engine) return;
  void settingsStore.patch({ ttsEngine: engine });
}

async function saveTtsCustomDraft(silent = false): Promise<boolean> {
  const nextUrl = ttsCustomUrlDraft.value.trim();
  const nextKey = ttsCustomKeyDraft.value;
  const nextModel = ttsCustomModelDraft.value.trim();
  const nextVoice = ttsCustomVoiceDraft.value.trim();
  if (
    nextUrl === s.data.ttsCustomUrl &&
    nextKey === s.data.ttsCustomKey &&
    nextModel === s.data.ttsCustomModel &&
    nextVoice === s.data.ttsCustomVoice
  ) {
    ttsNotice.value = null;
    return true;
  }
  const saved = await settingsStore.patch(
    {
      ttsCustomUrl: nextUrl,
      ttsCustomKey: nextKey,
      ttsCustomModel: nextModel,
      ttsCustomVoice: nextVoice,
    },
    silent,
  );
  if (saved) {
    ttsCustomUrlDraft.value = saved.ttsCustomUrl;
    ttsCustomKeyDraft.value = saved.ttsCustomKey;
    ttsCustomModelDraft.value = saved.ttsCustomModel;
    ttsCustomVoiceDraft.value = saved.ttsCustomVoice;
    ttsNotice.value = null;
    return true;
  }
  if (silent) {
    ttsNotice.value = "自定义 TTS 接口地址需以 http:// 或 https:// 开头";
  }
  return false;
}

async function saveAiDraft(silent = false): Promise<boolean> {
  const nextUrl = aiBaseUrlDraft.value.trim();
  const nextKey = aiApiKeyDraft.value.trim();
  const nextModel = aiModelDraft.value.trim();
  const nextPrompt = aiSystemPromptDraft.value.trim() || DEFAULT_AI_SYSTEM_PROMPT;
  if (
    nextUrl === s.data.aiBaseUrl &&
    nextKey === s.data.aiApiKey &&
    nextModel === s.data.aiModel &&
    nextPrompt === s.data.aiSystemPrompt
  ) {
    return true;
  }
  const saved = await settingsStore.patch(
    {
      aiBaseUrl: nextUrl,
      aiApiKey: nextKey,
      aiModel: nextModel,
      aiSystemPrompt: nextPrompt,
    },
    silent,
  );
  if (saved) {
    aiBaseUrlDraft.value = saved.aiBaseUrl;
    aiApiKeyDraft.value = saved.aiApiKey;
    aiModelDraft.value = saved.aiModel;
    aiSystemPromptDraft.value = saved.aiSystemPrompt;
    return true;
  }
  return false;
}

function applyAiPreset(preset: AiPresetOption) {
  aiBaseUrlDraft.value = preset.baseUrl;
  aiModelDraft.value = preset.model;
  aiNotice.value = null;
  aiNoticeError.value = false;
  void saveAiDraft();
}

function resetAiSystemPrompt() {
  aiSystemPromptDraft.value = DEFAULT_AI_SYSTEM_PROMPT;
  void saveAiDraft();
}

async function handleTestAiConnection() {
  if (aiTesting.value) return;
  aiNotice.value = null;
  aiNoticeError.value = false;
  const ok = await saveAiDraft(true);
  if (!ok) {
    aiNotice.value = "AI 接口地址需以 http:// 或 https:// 开头";
    aiNoticeError.value = true;
    return;
  }
  aiTesting.value = true;
  try {
    const message = await testAiConnection();
    aiNotice.value = message;
    aiNoticeError.value = false;
  } catch (err) {
    aiNotice.value = formatApiError(err, "AI 接口连接测试失败");
    aiNoticeError.value = true;
  } finally {
    aiTesting.value = false;
  }
}

async function saveWebDavDraft(silent = false): Promise<boolean> {
  const nextUrl = webdavUrlDraft.value.trim();
  const nextUser = webdavUsernameDraft.value.trim();
  const nextPass = webdavPasswordDraft.value;
  if (
    nextUrl === s.data.webdavUrl &&
    nextUser === s.data.webdavUsername &&
    nextPass === s.data.webdavPassword
  ) {
    return true;
  }
  const saved = await settingsStore.patch(
    {
      webdavUrl: nextUrl,
      webdavUsername: nextUser,
      webdavPassword: nextPass,
    },
    silent,
  );
  if (saved) {
    webdavUrlDraft.value = saved.webdavUrl;
    webdavUsernameDraft.value = saved.webdavUsername;
    webdavPasswordDraft.value = saved.webdavPassword;
    return true;
  }
  return false;
}

function applyWebDavPreset(preset: WebDavPresetOption) {
  webdavUrlDraft.value = preset.url;
  webdavNotice.value = null;
  webdavNoticeError.value = false;
  void saveWebDavDraft();
}

async function handleTestWebDavConnection() {
  if (webdavTesting.value || webdavSyncing.value) return;
  webdavNotice.value = null;
  webdavNoticeError.value = false;
  const ok = await saveWebDavDraft(true);
  if (!ok) {
    webdavNotice.value = "WebDAV 服务器地址需以 http:// 或 https:// 开头";
    webdavNoticeError.value = true;
    return;
  }
  webdavTesting.value = true;
  try {
    const message = await testWebdavConnection();
    webdavNotice.value = message;
    webdavNoticeError.value = false;
  } catch (err) {
    webdavNotice.value = formatApiError(err, "WebDAV 连接测试失败");
    webdavNoticeError.value = true;
  } finally {
    webdavTesting.value = false;
  }
}

async function handleSyncWebDavNow() {
  if (webdavSyncing.value || webdavTesting.value) return;
  webdavNotice.value = null;
  webdavNoticeError.value = false;
  const ok = await saveWebDavDraft(true);
  if (!ok) {
    webdavNotice.value = "WebDAV 服务器地址需以 http:// 或 https:// 开头";
    webdavNoticeError.value = true;
    return;
  }
  webdavSyncing.value = true;
  try {
    const res = await syncWebdavNow(false);
    settingsStore.syncWebDavLastSyncAt(res.syncedAt);
    const details: string[] = [];
    if (res.progressUpdated.length > 0) details.push(`更新 ${res.progressUpdated.length} 本进度`);
    if (res.booksImported > 0) details.push(`拉取 ${res.booksImported} 本新书`);
    if (res.booksUploaded > 0) details.push(`上传 ${res.booksUploaded} 本原书`);
    const mergedItems =
      res.bookmarksMerged + res.highlightsMerged + res.aiMessagesMerged + res.rulesMerged;
    if (mergedItems > 0) details.push(`合并 ${mergedItems} 条标注/规则`);
    if (res.statsMerged > 0) details.push(`合并 ${res.statsMerged} 天统计`);
    if (details.length > 0) {
      webdavNotice.value = `同步完成（${details.join("，")}）`;
    } else if (res.uploadedSnapshot) {
      webdavNotice.value = "同步完成，已推送本地最新状态至云端";
    } else {
      webdavNotice.value = "同步完成，云端与本地均已是最新状态";
    }
    webdavNoticeError.value = false;
  } catch (err) {
    webdavNotice.value = formatApiError(err, "WebDAV 同步失败");
    webdavNoticeError.value = true;
  } finally {
    webdavSyncing.value = false;
  }
}

function flushOpacity(explicit?: number) {
  if (opacityTimer !== null) {
    window.clearTimeout(opacityTimer);
    opacityTimer = null;
  }
  const target = explicit ?? pendingOpacity;
  pendingOpacity = null;
  if (target !== null) {
    void settingsStore.applyOpacity(target);
  }
}

function handleOpacityInput(event: Event) {
  const val = Number((event.target as HTMLInputElement).value);
  pendingOpacity = val;
  settingsStore.preview({ windowOpacity: val });
  if (opacityTimer !== null) {
    window.clearTimeout(opacityTimer);
  }
  opacityTimer = window.setTimeout(() => {
    opacityTimer = null;
    if (pendingOpacity !== null) {
      const next = pendingOpacity;
      pendingOpacity = null;
      void settingsStore.applyOpacity(next);
    }
  }, 150);
}

function setCloseBehavior(value: CloseBehavior) {
  if (s.data.closeBehavior === value) return;
  void settingsStore.patch({ closeBehavior: value });
}

function mapEventMainKey(event: KeyboardEvent): string | null {
  const code = event.code;
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^F([1-9]|1[0-2])$/.test(code)) return code;
  if (code === "Space") return "Space";
  if (code === "Backquote") return "Backquote";
  if (code === "Minus") return "Minus";
  if (code === "Equal") return "Equal";
  if (code === "BracketLeft") return "BracketLeft";
  if (code === "BracketRight") return "BracketRight";
  if (code === "Slash") return "Slash";
  return null;
}

function handleShortcutKeyDown(event: KeyboardEvent) {
  event.preventDefault();
  event.stopPropagation();

  if (event.key === "Escape") {
    recordingKey.value = false;
    (event.target as HTMLInputElement).blur();
    return;
  }
  if (event.key === "Backspace" || event.key === "Delete") {
    bossShortcut.value = "";
    bossError.value = null;
    return;
  }
  if (["Control", "Alt", "Shift", "Meta"].includes(event.key)) {
    return;
  }

  const mods: string[] = [];
  if (event.ctrlKey) mods.push("Ctrl");
  if (event.altKey) mods.push("Alt");
  if (event.shiftKey) mods.push("Shift");
  if (mods.length === 0) {
    bossError.value = "请至少搭配 Ctrl、Alt 或 Shift 修饰键";
    return;
  }

  const mainKey = mapEventMainKey(event);
  if (!mainKey) {
    bossError.value = "暂不支持该按键，请使用字母、数字或 F1～F12";
    return;
  }

  bossShortcut.value = `${mods.join("+")}+${mainKey}`;
  bossError.value = null;
}

async function applyBossKey(enabled: boolean, shortcut: string) {
  bossSaving.value = true;
  bossError.value = null;
  try {
    await setBossKey(enabled, shortcut);
    await settingsStore.load();
    syncBossDraftFromStore();
    toastStore.success(enabled ? `老板键已设为 ${s.data.bossKeyShortcut}` : "已关闭全局老板键");
  } catch (err) {
    if (err instanceof ApiError && err.code === "SHORTCUT_CONFLICT") {
      bossError.value = `热键「${shortcut}」已被系统或其他程序占用，请更换组合`;
    } else {
      bossError.value = formatApiError(err, "保存老板键失败");
    }
    bossEnabled.value = s.data.bossKeyEnabled;
  } finally {
    bossSaving.value = false;
  }
}

function handleToggleBossEnabled(event: Event) {
  const checked = (event.target as HTMLInputElement).checked;
  bossEnabled.value = checked;
  void applyBossKey(checked, bossShortcut.value.trim());
}

function pickPreset(preset: string) {
  bossShortcut.value = preset;
  bossError.value = null;
  if (bossEnabled.value) {
    void applyBossKey(true, preset);
  }
}

async function handleExportBackup() {
  if (backupBusy.value) return;
  try {
    const dest = await saveDialog({
      title: "导出 QuietRead 数据库备份",
      defaultPath: `quietread-backup-${todayStamp()}.db`,
      filters: [{ name: "SQLite 数据库备份", extensions: ["db"] }],
    });
    if (!dest) return;
    backupBusy.value = true;
    const summary = await exportBackup(dest);
    toastStore.success(
      `已导出备份（${summary.bookCount} 本书 / ${summary.bookmarkCount} 条书签，${formatFileSize(summary.sizeBytes)}）`,
      4000,
    );
  } catch (err) {
    toastStore.error(formatApiError(err, "导出备份失败"));
  } finally {
    backupBusy.value = false;
  }
}

async function handleImportBackup() {
  if (backupBusy.value) return;
  try {
    const selected = await openDialog({
      title: "选择要恢复的备份文件",
      multiple: false,
      directory: false,
      filters: [{ name: "SQLite 数据库备份", extensions: ["db"] }],
    });
    if (!selected || Array.isArray(selected)) return;

    const ok = await confirm(
      "导入备份将覆盖当前的书架记录、阅读进度、书签、标签、净化规则与全部设置（不含本地书籍缓存副本）。确定继续恢复吗？",
      {
        title: "恢复数据库备份",
        kind: "warning",
        okLabel: "确认恢复",
        cancelLabel: "取消",
      },
    );
    if (!ok) return;

    backupBusy.value = true;
    const summary = await importBackup(selected);
    await settingsStore.load();
    syncBossDraftFromStore();
    syncBridgeDraftFromStore();
    await loadInfo();
    emit("restored");
    toastStore.success(
      `备份已恢复（${summary.bookCount} 本书 / ${summary.bookmarkCount} 条书签 / ${summary.ruleCount} 条规则）`,
      4200,
    );
  } catch (err) {
    toastStore.error(formatApiError(err, "恢复备份失败"));
  } finally {
    backupBusy.value = false;
  }
}

async function copyDataDir() {
  if (!appInfo.value?.dataDir) return;
  try {
    await navigator.clipboard.writeText(appInfo.value.dataDir);
    toastStore.info("已复制数据目录路径");
  } catch {
    toastStore.error("复制失败，请手动选中复制");
  }
}

function handleGlobalKeyDown(event: KeyboardEvent) {
  if (props.open && event.key === "Escape" && !recordingKey.value) {
    emit("close");
  }
}

watch(
  () => props.open,
  (isOpen) => {
    updaterStore.clearManualNotice();
    watchNotice.value = null;
    bridgeNotice.value = null;
    opdsNotice.value = null;
    ttsNotice.value = null;
    aiNotice.value = null;
    webdavNotice.value = null;
    if (isOpen) {
      syncBossDraftFromStore();
      syncBridgeDraftFromStore();
      void loadInfo();
    } else {
      flushOpacity();
      if (s.data.tomatoBridgeMode === "external") {
        void saveExternalBridgeDraft(true);
      }
      void saveOpdsDraft(true);
      void saveTtsCustomDraft(true);
      void saveAiDraft(true);
      void saveWebDavDraft(true);
    }
  },
);

onMounted(() => {
  window.addEventListener("keydown", handleGlobalKeyDown);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleGlobalKeyDown);
  flushOpacity();
});
</script>

<template>
  <div v-if="open" class="modal-backdrop" @click.self="emit('close')">
    <section class="modal-card" role="dialog" aria-modal="true" aria-label="系统设置">
      <header class="modal-header">
        <h2 class="modal-title">设置</h2>
        <button type="button" class="icon-btn" title="关闭 (Esc)" aria-label="关闭" @click="emit('close')">
          <X :size="15" :stroke-width="1.6" />
        </button>
      </header>

      <div class="modal-scroll">
        <!-- 窗口与启动 -->
        <section class="section">
          <h3 class="section-title">窗口与启动</h3>

          <div class="setting-row">
            <div class="setting-label">关闭按钮行为</div>
            <div class="seg-group">
              <button
                type="button"
                class="seg-btn"
                :class="{ 'is-active': s.data.closeBehavior === 'exit' }"
                @click="setCloseBehavior('exit')"
              >
                直接退出
              </button>
              <button
                type="button"
                class="seg-btn"
                :class="{ 'is-active': s.data.closeBehavior === 'tray' }"
                @click="setCloseBehavior('tray')"
              >
                最小化到托盘
              </button>
            </div>
          </div>

          <label class="setting-row is-clickable">
            <span class="setting-label">启动时默认置顶窗口</span>
            <input
              type="checkbox"
              class="setting-check"
              :checked="s.data.alwaysOnTop"
              @change="settingsStore.patch({ alwaysOnTop: ($event.target as HTMLInputElement).checked })"
            />
          </label>

          <label class="setting-row is-clickable">
            <span class="setting-label">启动时自动恢复上次阅读书籍</span>
            <input
              type="checkbox"
              class="setting-check"
              :checked="s.data.autoRestoreLastBook"
              @change="
                settingsStore.patch({ autoRestoreLastBook: ($event.target as HTMLInputElement).checked })
              "
            />
          </label>

          <label class="setting-row is-clickable">
            <span class="setting-label">导入 TXT 时合并非句末硬换行</span>
            <input
              type="checkbox"
              class="setting-check"
              :checked="s.data.fixLineBreaks"
              @change="settingsStore.patch({ fixLineBreaks: ($event.target as HTMLInputElement).checked })"
            />
          </label>

          <div class="setting-stack">
            <div class="setting-row">
              <span class="setting-label">默认窗口不透明度</span>
              <span class="setting-value">{{ Math.round(s.data.windowOpacity * 100) }}%</span>
            </div>
            <input
              type="range"
              class="setting-range"
              min="0.35"
              max="1"
              step="0.05"
              :value="s.data.windowOpacity"
              @input="handleOpacityInput"
              @change="flushOpacity(Number(($event.target as HTMLInputElement).value))"
            />
          </div>

          <label class="setting-row is-clickable">
            <span class="setting-label">跟随 Windows 深浅色自动切换主题</span>
            <input
              type="checkbox"
              class="setting-check"
              :checked="s.data.followSystemTheme"
              @change="
                settingsStore.patch({
                  followSystemTheme: ($event.target as HTMLInputElement).checked,
                })
              "
            />
          </label>

          <div v-if="s.data.followSystemTheme" class="setting-row">
            <div class="setting-label">日间偏好纸色</div>
            <div class="seg-group">
              <button
                v-for="item in DAY_THEMES"
                :key="item.value"
                type="button"
                class="seg-btn"
                :class="{ 'is-active': s.data.dayTheme === item.value }"
                @click="settingsStore.patch({ dayTheme: item.value })"
              >
                {{ item.label }}
              </button>
            </div>
          </div>

          <label class="setting-row is-clickable">
            <span class="setting-label">摸鱼小窗（Alt+M）默认置顶</span>
            <input
              type="checkbox"
              class="setting-check"
              :checked="s.data.miniWindowAlwaysOnTop"
              @change="
                settingsStore.patch({
                  miniWindowAlwaysOnTop: ($event.target as HTMLInputElement).checked,
                })
              "
            />
          </label>

          <div class="setting-stack">
            <div class="setting-row">
              <span class="setting-label">摸鱼小窗不透明度</span>
              <span class="setting-value">{{ s.data.miniWindowOpacity }}%</span>
            </div>
            <input
              type="range"
              class="setting-range"
              min="30"
              max="100"
              step="5"
              :value="s.data.miniWindowOpacity"
              @input="
                settingsStore.preview({
                  miniWindowOpacity: Number(($event.target as HTMLInputElement).value),
                })
              "
              @change="
                settingsStore.patch({
                  miniWindowOpacity: Number(($event.target as HTMLInputElement).value),
                })
              "
            />
            <span class="setting-sub">
              已记住小窗尺寸：{{ s.data.miniWindowWidth }} × {{ s.data.miniWindowHeight }} px（拖拽小窗边缘自动保存）
            </span>
          </div>
        </section>

        <!-- 全局老板键 -->
        <section class="section">
          <h3 class="section-title">全局老板键</h3>

          <label class="setting-row is-clickable">
            <span class="setting-label">启用快捷键快速隐藏 / 恢复窗口</span>
            <input
              type="checkbox"
              class="setting-check"
              :checked="bossEnabled"
              :disabled="bossSaving"
              @change="handleToggleBossEnabled"
            />
          </label>

          <div class="boss-row">
            <input
              type="text"
              class="shortcut-input"
              :class="{ 'is-recording': recordingKey }"
              :value="recordingKey ? '请按下组合键…' : bossShortcut"
              readonly
              aria-label="全局老板键快捷键"
              @focus="recordingKey = true"
              @blur="recordingKey = false"
              @keydown="handleShortcutKeyDown"
            />
            <button
              type="button"
              class="btn"
              :disabled="bossSaving || !bossShortcut.trim()"
              @click="applyBossKey(true, bossShortcut.trim())"
            >
              {{ bossSaving ? "保存中…" : "应用" }}
            </button>
          </div>

          <div class="preset-row">
            <span class="preset-label">预设：</span>
            <button
              v-for="preset in BOSS_KEY_PRESETS"
              :key="preset"
              type="button"
              class="preset-chip"
              :class="{ 'is-active': bossShortcut.toLowerCase() === preset.toLowerCase() }"
              @click="pickPreset(preset)"
            >
              {{ preset }}
            </button>
          </div>

          <p v-if="bossError" class="boss-error">{{ bossError }}</p>
        </section>

        <!-- 搜书与监听目录 -->
        <section class="section">
          <h3 class="section-title">搜书与监听目录</h3>

          <label class="setting-row is-clickable">
            <span class="setting-label">自动监听文件夹（仅顶层目录）</span>
            <input
              type="checkbox"
              class="setting-check"
              :checked="s.data.watchFolderEnabled"
              @change="
                settingsStore.patch({ watchFolderEnabled: ($event.target as HTMLInputElement).checked })
              "
            />
          </label>

          <div class="path-picker-row">
            <div class="info-path-box path-grow">
              <span
                class="info-path text-ellipsis"
                :class="{ 'is-placeholder': !s.data.watchFolderPath }"
                :title="s.data.watchFolderPath || '未选择文件夹'"
              >
                {{ s.data.watchFolderPath || "未选择监听文件夹" }}
              </span>
              <button
                v-if="s.data.watchFolderPath"
                type="button"
                class="icon-btn copy-btn"
                title="清空路径"
                aria-label="清空监听文件夹路径"
                @click="clearWatchFolder"
              >
                <X :size="12" :stroke-width="1.6" />
              </button>
            </div>
            <button type="button" class="btn compact-btn" @click="void pickWatchFolder()">
              <FolderOpen :size="13" :stroke-width="1.6" />
              <span>选择</span>
            </button>
            <button
              type="button"
              class="btn compact-btn"
              :disabled="scanBusy || !s.data.watchFolderPath"
              @click="void handleScanWatchFolder()"
            >
              <RefreshCw :size="13" :stroke-width="1.6" :class="{ 'is-spinning': scanBusy }" />
              <span>{{ scanBusy ? "扫描中…" : "立即扫描" }}</span>
            </button>
          </div>
          <p v-if="watchNotice" class="update-notice" :class="{ 'is-error': watchNoticeError }">
            {{ watchNotice }}
          </p>

          <div class="sub-divider" />

          <div class="setting-row">
            <div class="setting-label">番茄下载器桥接</div>
            <div class="seg-group">
              <button
                type="button"
                class="seg-btn"
                :class="{ 'is-active': s.data.tomatoBridgeMode === 'managed' }"
                @click="setBridgeMode('managed')"
              >
                托管本地程序
              </button>
              <button
                type="button"
                class="seg-btn"
                :class="{ 'is-active': s.data.tomatoBridgeMode === 'external' }"
                @click="setBridgeMode('external')"
              >
                连接已有服务
              </button>
            </div>
          </div>

          <template v-if="s.data.tomatoBridgeMode === 'managed'">
            <div class="path-picker-row">
              <div class="info-path-box path-grow">
                <span
                  class="info-path text-ellipsis"
                  :class="{ 'is-placeholder': !s.data.tomatoExePath }"
                  :title="s.data.tomatoExePath || '未选择可执行文件'"
                >
                  {{ s.data.tomatoExePath || "未选择 Tomato-Novel-Downloader.exe" }}
                </span>
                <button
                  v-if="s.data.tomatoExePath"
                  type="button"
                  class="icon-btn copy-btn"
                  title="清空路径"
                  aria-label="清空下载器路径"
                  @click="clearTomatoExe"
                >
                  <X :size="12" :stroke-width="1.6" />
                </button>
              </div>
              <button type="button" class="btn compact-btn" @click="void pickTomatoExe()">
                <FolderOpen :size="13" :stroke-width="1.6" />
                <span>选择</span>
              </button>
            </div>
            <p class="section-desc">
              仅在搜书、下载或追更时于后台静默按需启动，QuietRead 退出时自动停止。
            </p>
          </template>

          <template v-else>
            <div class="field-stack">
              <label class="field-label" for="tomato-server-url">Web 服务地址</label>
              <input
                id="tomato-server-url"
                v-model="serverUrlDraft"
                type="text"
                class="text-input"
                placeholder="http://127.0.0.1:18423"
                @blur="void saveExternalBridgeDraft()"
                @keydown.enter.prevent="void saveExternalBridgeDraft()"
              />
            </div>
            <div class="field-stack">
              <label class="field-label" for="tomato-server-password">访问密码（可选）</label>
              <input
                id="tomato-server-password"
                v-model="passwordDraft"
                type="password"
                class="text-input"
                placeholder="未开启密码锁可留空"
                @blur="void saveExternalBridgeDraft()"
                @keydown.enter.prevent="void saveExternalBridgeDraft()"
              />
            </div>
          </template>

          <div class="setting-row">
            <div class="setting-label">默认下载格式</div>
            <div class="bridge-footer-controls">
              <div class="seg-group">
                <button
                  type="button"
                  class="seg-btn"
                  :class="{ 'is-active': s.data.tomatoOutputFormat === 'epub' }"
                  @click="setOutputFormat('epub')"
                >
                  EPUB
                </button>
                <button
                  type="button"
                  class="seg-btn"
                  :class="{ 'is-active': s.data.tomatoOutputFormat === 'txt' }"
                  @click="setOutputFormat('txt')"
                >
                  TXT
                </button>
              </div>
              <button
                type="button"
                class="btn check-update-btn"
                :disabled="bridgeTesting"
                @click="void handleTestBridgeConnection()"
              >
                <RefreshCw :size="13" :stroke-width="1.6" :class="{ 'is-spinning': bridgeTesting }" />
                <span>{{ bridgeTesting ? "测试中…" : "测试连接" }}</span>
              </button>
            </div>
          </div>
          <p v-if="bridgeNotice" class="update-notice" :class="{ 'is-error': bridgeNoticeError }">
            {{ bridgeNotice }}
          </p>

          <div class="sub-divider" />

          <div class="setting-row">
            <div class="setting-label">OPDS 电子书库</div>
            <button
              type="button"
              class="btn check-update-btn"
              :disabled="opdsTesting"
              @click="void handleTestOpdsConnection()"
            >
              <RefreshCw :size="13" :stroke-width="1.6" :class="{ 'is-spinning': opdsTesting }" />
              <span>{{ opdsTesting ? "测试中…" : "测试连接" }}</span>
            </button>
          </div>

          <div class="field-stack">
            <label class="field-label" for="opds-base-url">OPDS 目录地址</label>
            <input
              id="opds-base-url"
              v-model="opdsUrlDraft"
              type="text"
              class="text-input"
              placeholder="http://127.0.0.1:8080/opds"
              @blur="void saveOpdsDraft()"
              @keydown.enter.prevent="void saveOpdsDraft()"
            />
          </div>

          <div class="field-grid-2">
            <div class="field-stack">
              <label class="field-label" for="opds-username">用户名（可选）</label>
              <input
                id="opds-username"
                v-model="opdsUsernameDraft"
                type="text"
                class="text-input"
                placeholder="公开书库可留空"
                @blur="void saveOpdsDraft()"
                @keydown.enter.prevent="void saveOpdsDraft()"
              />
            </div>
            <div class="field-stack">
              <label class="field-label" for="opds-password">密码（可选）</label>
              <input
                id="opds-password"
                v-model="opdsPasswordDraft"
                type="password"
                class="text-input"
                placeholder="加密存储，不随备份导出"
                @blur="void saveOpdsDraft()"
                @keydown.enter.prevent="void saveOpdsDraft()"
              />
            </div>
          </div>

          <p class="section-desc">
            兼容 Calibre、Komga、Kavita 等标准 Atom OPDS 书源，优先下载 EPUB，其次 TXT。
          </p>
          <p v-if="opdsNotice" class="update-notice" :class="{ 'is-error': opdsNoticeError }">
            {{ opdsNotice }}
          </p>
        </section>

        <!-- 听书引擎 -->
        <section class="section">
          <h3 class="section-title">听书引擎</h3>

          <div class="setting-row">
            <div class="setting-label">默认语音引擎</div>
            <div class="seg-group">
              <button
                v-for="item in TTS_ENGINES"
                :key="item.value"
                type="button"
                class="seg-btn"
                :class="{ 'is-active': s.data.ttsEngine === item.value }"
                @click="setTtsEngine(item.value)"
              >
                {{ item.label }}
              </button>
            </div>
          </div>

          <p class="section-desc">
            默认优先使用 Windows 本地离线语音；切换为在线或自定义引擎后，若遇断网或接口异常将自动降级回本地离线语音续读。
          </p>

          <div v-if="s.data.ttsEngine === 'edge'" class="field-stack">
            <label class="field-label" for="tts-edge-voice">微软在线神经音色</label>
            <select
              id="tts-edge-voice"
              class="text-input"
              :value="s.data.ttsEdgeVoice"
              @change="
                settingsStore.patch({ ttsEdgeVoice: ($event.target as HTMLSelectElement).value })
              "
            >
              <option v-for="v in DEFAULT_EDGE_VOICES" :key="v.id" :value="v.id">
                {{ v.label }}
              </option>
            </select>
          </div>

          <template v-else-if="s.data.ttsEngine === 'custom'">
            <div class="field-stack">
              <label class="field-label" for="tts-custom-url">OpenAI 兼容接口地址</label>
              <input
                id="tts-custom-url"
                v-model="ttsCustomUrlDraft"
                type="text"
                class="text-input"
                placeholder="http://127.0.0.1:8880"
                @blur="void saveTtsCustomDraft()"
                @keydown.enter.prevent="void saveTtsCustomDraft()"
              />
            </div>
            <div class="field-stack">
              <label class="field-label" for="tts-custom-key">API Key（可选）</label>
              <input
                id="tts-custom-key"
                v-model="ttsCustomKeyDraft"
                type="password"
                class="text-input"
                placeholder="加密存储，不随备份导出"
                @blur="void saveTtsCustomDraft()"
                @keydown.enter.prevent="void saveTtsCustomDraft()"
              />
            </div>
            <div class="field-grid-2">
              <div class="field-stack">
                <label class="field-label" for="tts-custom-model">模型名称</label>
                <input
                  id="tts-custom-model"
                  v-model="ttsCustomModelDraft"
                  type="text"
                  class="text-input"
                  placeholder="tts-1"
                  @blur="void saveTtsCustomDraft()"
                  @keydown.enter.prevent="void saveTtsCustomDraft()"
                />
              </div>
              <div class="field-stack">
                <label class="field-label" for="tts-custom-voice">音色名称</label>
                <input
                  id="tts-custom-voice"
                  v-model="ttsCustomVoiceDraft"
                  type="text"
                  class="text-input"
                  placeholder="alloy"
                  @blur="void saveTtsCustomDraft()"
                  @keydown.enter.prevent="void saveTtsCustomDraft()"
                />
              </div>
            </div>
            <p class="section-desc">
              兼容本机 Kokoro / Fish-Speech / GPT-SoVITS 或云端接口；仅填写基础地址或 /v1 时将自动补全 /v1/audio/speech。
            </p>
            <p v-if="ttsNotice" class="update-notice is-error">{{ ttsNotice }}</p>
          </template>
        </section>

        <!-- AI 阅读小助手 -->
        <section class="section">
          <div class="section-head-row">
            <h3 class="section-title">AI 阅读小助手</h3>
            <button
              type="button"
              class="btn check-update-btn"
              :disabled="aiTesting"
              @click="void handleTestAiConnection()"
            >
              <RefreshCw :size="13" :stroke-width="1.6" :class="{ 'is-spinning': aiTesting }" />
              <span>{{ aiTesting ? "测试中…" : "测试连接" }}</span>
            </button>
          </div>

          <div class="preset-row">
            <span class="preset-label">快速填充：</span>
            <button
              v-for="preset in AI_PROVIDER_PRESETS"
              :key="preset.label"
              type="button"
              class="preset-chip"
              :class="{ 'is-active': aiBaseUrlDraft.trim() === preset.baseUrl }"
              @click="applyAiPreset(preset)"
            >
              {{ preset.label }}
            </button>
          </div>

          <div class="field-stack">
            <label class="field-label" for="ai-base-url">接口地址（Base URL）</label>
            <input
              id="ai-base-url"
              v-model="aiBaseUrlDraft"
              type="text"
              class="text-input"
              placeholder="https://api.deepseek.com/v1"
              @blur="void saveAiDraft()"
              @keydown.enter.prevent="void saveAiDraft()"
            />
          </div>

          <div class="field-grid-2">
            <div class="field-stack">
              <label class="field-label" for="ai-model">模型名称（Model）</label>
              <input
                id="ai-model"
                v-model="aiModelDraft"
                type="text"
                class="text-input"
                placeholder="deepseek-chat"
                @blur="void saveAiDraft()"
                @keydown.enter.prevent="void saveAiDraft()"
              />
            </div>
            <div class="field-stack">
              <label class="field-label" for="ai-api-key">API Key</label>
              <input
                id="ai-api-key"
                v-model="aiApiKeyDraft"
                type="password"
                class="text-input"
                placeholder="本地服务可留空"
                @blur="void saveAiDraft()"
                @keydown.enter.prevent="void saveAiDraft()"
              />
            </div>
          </div>

          <div class="collapse-row">
            <button
              type="button"
              class="collapse-toggle"
              @click="aiPromptExpanded = !aiPromptExpanded"
            >
              <ChevronDown v-if="aiPromptExpanded" :size="13" :stroke-width="1.6" />
              <ChevronRight v-else :size="13" :stroke-width="1.6" />
              <span>系统提示词（System Prompt）</span>
            </button>
            <button
              v-if="aiPromptExpanded"
              type="button"
              class="reset-inline-btn"
              @click="resetAiSystemPrompt"
            >
              恢复默认
            </button>
          </div>

          <textarea
            v-if="aiPromptExpanded"
            v-model="aiSystemPromptDraft"
            class="prompt-textarea"
            rows="3"
            maxlength="2000"
            @blur="void saveAiDraft()"
          />

          <p class="section-desc">
            支持 OpenAI 兼容的 /chat/completions 接口；API Key 使用 Windows DPAPI 加密存储，导出备份时自动清除。
          </p>
          <p v-if="aiNotice" class="update-notice" :class="{ 'is-error': aiNoticeError }">
            {{ aiNotice }}
          </p>
        </section>

        <!-- WebDAV 云同步 -->
        <section class="section">
          <div class="section-head-row">
            <h3 class="section-title">WebDAV 云同步</h3>
            <div class="webdav-actions">
              <button
                type="button"
                class="btn check-update-btn"
                :disabled="webdavTesting || webdavSyncing"
                @click="void handleTestWebDavConnection()"
              >
                <RefreshCw :size="13" :stroke-width="1.6" :class="{ 'is-spinning': webdavTesting }" />
                <span>{{ webdavTesting ? "测试中…" : "测试连接" }}</span>
              </button>
              <button
                type="button"
                class="btn check-update-btn"
                :disabled="webdavSyncing || webdavTesting"
                @click="void handleSyncWebDavNow()"
              >
                <RefreshCw :size="13" :stroke-width="1.6" :class="{ 'is-spinning': webdavSyncing }" />
                <span>{{ webdavSyncing ? "同步中…" : "立即同步" }}</span>
              </button>
            </div>
          </div>

          <div class="preset-row">
            <span class="preset-label">快速填充：</span>
            <button
              v-for="preset in WEBDAV_PRESETS"
              :key="preset.label"
              type="button"
              class="preset-chip"
              :class="{ 'is-active': webdavUrlDraft.trim().replace(/\/+$/, '') === preset.url.replace(/\/+$/, '') }"
              @click="applyWebDavPreset(preset)"
            >
              {{ preset.label }}
            </button>
          </div>

          <div class="field-stack">
            <label class="field-label" for="webdav-url">服务器地址</label>
            <input
              id="webdav-url"
              v-model="webdavUrlDraft"
              type="text"
              class="text-input"
              placeholder="https://webdav.123pan.cn/webdav"
              @blur="void saveWebDavDraft()"
              @keydown.enter.prevent="void saveWebDavDraft()"
            />
          </div>

          <div class="field-grid-2">
            <div class="field-stack">
              <label class="field-label" for="webdav-username">账号</label>
              <input
                id="webdav-username"
                v-model="webdavUsernameDraft"
                type="text"
                class="text-input"
                placeholder="WebDAV 用户名或邮箱"
                @blur="void saveWebDavDraft()"
                @keydown.enter.prevent="void saveWebDavDraft()"
              />
            </div>
            <div class="field-stack">
              <label class="field-label" for="webdav-password">应用密码</label>
              <input
                id="webdav-password"
                v-model="webdavPasswordDraft"
                type="password"
                class="text-input"
                placeholder="DPAPI 加密存储，不上传云端"
                @blur="void saveWebDavDraft()"
                @keydown.enter.prevent="void saveWebDavDraft()"
              />
            </div>
          </div>

          <label class="setting-row is-clickable">
            <span class="setting-label">启用自动同步（启动拉取、返回书架与退出前推送）</span>
            <input
              type="checkbox"
              class="setting-check"
              :checked="s.data.webdavEnabled"
              @change="
                settingsStore.patch({ webdavEnabled: ($event.target as HTMLInputElement).checked })
              "
            />
          </label>

          <label class="setting-row is-clickable">
            <span class="setting-label">同步原书文件（小于 50 MiB 的 EPUB / TXT）</span>
            <input
              type="checkbox"
              class="setting-check"
              :checked="s.data.webdavSyncBooks"
              @change="
                settingsStore.patch({ webdavSyncBooks: ($event.target as HTMLInputElement).checked })
              "
            />
          </label>

          <div class="info-row">
            <span class="info-key">最近同步时间</span>
            <span class="info-val">{{ formatDateTime(s.data.webdavLastSyncAt) }}</span>
          </div>

          <p class="section-desc">
            兼容 123云盘、坚果云及标准 WebDAV 服务，自动管理 /QuietRead/ 目录；云端仅同步进度、标注、对话、净化规则与统计，严禁上传任何密钥与本机路径。
          </p>
          <p v-if="webdavNotice" class="update-notice" :class="{ 'is-error': webdavNoticeError }">
            {{ webdavNotice }}
          </p>
        </section>

        <!-- 数据备份与恢复 -->
        <section class="section">
          <h3 class="section-title">数据备份与恢复</h3>
          <p class="section-desc">
            包含书架记录、阅读进度、书签、标签、净化规则与配置（不含本地 TXT / EPUB 缓存副本）。
          </p>
          <div class="backup-actions">
            <button type="button" class="btn" :disabled="backupBusy" @click="handleExportBackup">
              <Download :size="13" :stroke-width="1.6" />
              <span>导出备份</span>
            </button>
            <button type="button" class="btn" :disabled="backupBusy" @click="handleImportBackup">
              <Upload :size="13" :stroke-width="1.6" />
              <span>导入恢复</span>
            </button>
          </div>
        </section>

        <!-- 关于与更新 -->
        <section class="section">
          <h3 class="section-title">关于与更新</h3>
          <div v-if="infoLoading && !appInfo" class="section-desc">正在读取应用信息…</div>
          <div v-else-if="appInfo" class="info-list">
            <div class="info-row">
              <div class="version-inline">
                <span class="info-key">当前版本</span>
                <span class="info-val">v{{ appInfo.version }}</span>
              </div>
              <button
                type="button"
                class="btn check-update-btn"
                :disabled="u.checking || u.phase === 'downloading' || u.phase === 'installing'"
                @click="void updaterStore.checkForUpdate({ silent: false })"
              >
                <RefreshCw :size="13" :stroke-width="1.6" :class="{ 'is-spinning': u.checking }" />
                <span>{{ u.checking ? "检查中…" : "检查更新" }}</span>
              </button>
            </div>
            <p
              v-if="u.manualNotice"
              class="update-notice"
              :class="{ 'is-error': u.manualNoticeKind === 'error' }"
            >
              {{ u.manualNotice }}
            </p>
            <div class="info-row">
              <span class="info-key">数据库体积</span>
              <span class="info-val">{{ formatFileSize(appInfo.dbSizeBytes) }}</span>
            </div>
            <div class="info-row">
              <span class="info-key">缓存与封面</span>
              <span class="info-val">{{ formatFileSize(appInfo.cacheSizeBytes) }}</span>
            </div>
            <div class="info-path-row">
              <span class="info-key">数据目录</span>
              <div class="info-path-box">
                <span class="info-path text-ellipsis" :title="appInfo.dataDir">{{ appInfo.dataDir }}</span>
                <button
                  type="button"
                  class="icon-btn copy-btn"
                  title="复制路径"
                  aria-label="复制数据目录路径"
                  @click="copyDataDir"
                >
                  <Copy :size="13" :stroke-width="1.6" />
                </button>
              </div>
            </div>
          </div>
        </section>
      </div>
    </section>
  </div>
</template>

<style scoped>
.modal-backdrop {
  position: fixed;
  inset: 0;
  z-index: 70;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 24px;
  background-color: var(--backdrop-dim);
}

.modal-card {
  display: flex;
  flex-direction: column;
  width: 100%;
  max-width: 496px;
  max-height: 84vh;
  border-radius: var(--radius-md);
  border: 1px solid var(--border-strong);
  background-color: var(--bg-elevated);
  box-shadow: var(--shadow-subtle);
  overflow: hidden;
}

.modal-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  height: 44px;
  padding: 0 10px 0 20px;
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.modal-title {
  margin: 0;
  font-size: 14px;
  font-weight: 500;
}

.modal-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 6px 20px 20px;
}

.section {
  display: flex;
  flex-direction: column;
  gap: 11px;
  padding: 16px 0;
  border-bottom: 1px solid var(--border-subtle);
}

.section:last-child {
  border-bottom: none;
  padding-bottom: 4px;
}

.section-title {
  margin: 0;
  font-size: 12px;
  font-weight: 500;
  letter-spacing: 0.03em;
  color: var(--text-secondary);
}

.section-desc {
  margin: 0;
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-muted);
}

.setting-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  min-height: 26px;
}

.setting-row.is-clickable {
  cursor: pointer;
}

.setting-stack {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.setting-label {
  font-size: 13px;
  color: var(--text-primary);
}

.setting-value {
  font-size: 12px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.setting-check {
  accent-color: var(--accent);
  cursor: pointer;
}

.setting-range {
  width: 100%;
  accent-color: var(--accent);
  cursor: pointer;
}

.seg-group {
  display: inline-flex;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  overflow: hidden;
}

.seg-btn {
  height: 26px;
  padding: 0 10px;
  font-size: 12px;
  color: var(--text-secondary);
  background-color: var(--bg-page);
}

.seg-btn + .seg-btn {
  border-left: 1px solid var(--border-subtle);
}

.seg-btn.is-active {
  background-color: var(--bg-active);
  color: var(--text-primary);
  font-weight: 500;
}

.boss-row {
  display: flex;
  align-items: center;
  gap: 8px;
}

.shortcut-input {
  flex: 1;
  height: 30px;
  padding: 0 10px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-family: Consolas, "Cascadia Mono", monospace;
  font-size: 12.5px;
  cursor: pointer;
}

.shortcut-input.is-recording {
  border-color: var(--accent);
  color: var(--text-secondary);
}

.preset-row {
  display: flex;
  align-items: center;
  gap: 6px;
}

.preset-label {
  font-size: 11.5px;
  color: var(--text-muted);
}

.preset-chip {
  height: 23px;
  padding: 0 8px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  font-family: Consolas, "Cascadia Mono", monospace;
  font-size: 11px;
  color: var(--text-secondary);
}

.preset-chip:hover {
  border-color: var(--border-strong);
  color: var(--text-primary);
}

.preset-chip.is-active {
  border-color: var(--accent);
  background-color: var(--bg-active);
  color: var(--text-primary);
}

.boss-error {
  margin: 0;
  font-size: 12px;
  color: var(--danger);
}

.backup-actions {
  display: flex;
  align-items: center;
  gap: 10px;
}

.path-picker-row {
  display: flex;
  align-items: center;
  gap: 6px;
}

.path-grow {
  flex: 1;
  min-width: 0;
  height: 30px;
}

.info-path.is-placeholder {
  font-family: var(--font-ui);
  color: var(--text-muted);
  user-select: none;
}

.compact-btn {
  height: 30px;
  padding: 0 10px;
  font-size: 12px;
  flex-shrink: 0;
}

.sub-divider {
  height: 1px;
  margin: 4px 0;
  background-color: var(--border-subtle);
}

.field-stack {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.field-label {
  font-size: 12px;
  color: var(--text-secondary);
}

.text-input {
  width: 100%;
  height: 30px;
  padding: 0 10px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-size: 12.5px;
}

.text-input:focus {
  border-color: var(--border-strong);
  background-color: var(--bg-elevated);
}

.bridge-footer-controls {
  display: flex;
  align-items: center;
  gap: 8px;
}

.info-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.info-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 12.5px;
}

.info-key {
  color: var(--text-secondary);
  font-size: 12.5px;
}

.info-val {
  color: var(--text-primary);
  font-variant-numeric: tabular-nums;
}

.version-inline {
  display: flex;
  align-items: center;
  gap: 8px;
}

.check-update-btn {
  height: 26px;
  padding: 0 10px;
  font-size: 12px;
}

.is-spinning {
  animation: spin 0.9s linear infinite;
}

@keyframes spin {
  from {
    transform: rotate(0deg);
  }
  to {
    transform: rotate(360deg);
  }
}

.update-notice {
  margin: -2px 0 2px;
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-secondary);
}

.update-notice.is-error {
  color: var(--danger);
}

.info-path-row {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding-top: 2px;
}

.info-path-box {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 4px 4px 4px 9px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
}

.info-path {
  flex: 1;
  min-width: 0;
  font-family: Consolas, "Cascadia Mono", monospace;
  font-size: 11.5px;
  color: var(--text-secondary);
  user-select: text;
}

.copy-btn {
  width: 24px;
  height: 24px;
  flex-shrink: 0;
}
.field-grid-2 {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}

.section-head-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.section-head-row .section-title {
  margin: 0;
}

.webdav-actions {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.collapse-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.collapse-toggle {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 12px;
  color: var(--text-secondary);
  padding: 2px 0;
}

.collapse-toggle:hover {
  color: var(--text-primary);
}

.reset-inline-btn {
  font-size: 11.5px;
  color: var(--text-muted);
  padding: 2px 4px;
}

.reset-inline-btn:hover {
  color: var(--text-primary);
}

.prompt-textarea {
  width: 100%;
  padding: 7px 9px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-family: var(--font-ui);
  font-size: 12px;
  line-height: 1.55;
  resize: vertical;
}

.prompt-textarea:focus {
  outline: none;
  border-color: var(--border-strong);
}

</style>
