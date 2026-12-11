<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { confirm, open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { Copy, Download, FolderOpen, RefreshCw, Upload, X } from "lucide-vue-next";
import { formatApiError } from "@/api/client";
import { scanWatchFolder } from "@/api/provider";
import { exportBackup, getAppInfo, importBackup, setBossKey } from "@/api/system";
import { providerStore } from "@/stores/provider";
import { settingsStore } from "@/stores/settings";
import { toastStore } from "@/stores/toast";
import { updaterStore } from "@/stores/updater";
import {
  ApiError,
  type AppInfo,
  type CloseBehavior,
  type DayThemeId,
  type TomatoBridgeMode,
  type TomatoOutputFormat,
} from "@/types";
import { formatFileSize } from "@/utils/format";

const BOSS_KEY_PRESETS = ["Alt+Q", "Ctrl+Shift+H"] as const;
const DAY_THEMES: { value: DayThemeId; label: string }[] = [
  { value: "paper", label: "素白" },
  { value: "sepia", label: "羊皮" },
  { value: "sage", label: "护眼" },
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
    if (isOpen) {
      syncBossDraftFromStore();
      syncBridgeDraftFromStore();
      void loadInfo();
    } else {
      flushOpacity();
      if (s.data.tomatoBridgeMode === "external") {
        void saveExternalBridgeDraft(true);
      }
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
</style>
