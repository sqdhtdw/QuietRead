<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from "vue";
import { confirm, open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { Download, RefreshCw, Upload } from "lucide-vue-next";
import { formatApiError } from "@/api/client";
import { exportBackup, importBackup } from "@/api/system";
import { WEBDAV_PRESETS, syncWebdavNow, testWebdavConnection } from "@/api/webdav";
import { settingsStore } from "@/stores/settings";
import { toastStore } from "@/stores/toast";
import type { WebDavPresetOption } from "@/types";
import { formatDateTime, formatFileSize } from "@/utils/format";

const emit = defineEmits<{
  restored: [];
}>();

const s = settingsStore.state;

const webdavUrlDraft = ref(s.data.webdavUrl || "");
const webdavUsernameDraft = ref(s.data.webdavUsername || "");
const webdavPasswordDraft = ref(s.data.webdavPassword || "");
const webdavTesting = ref(false);
const webdavSyncing = ref(false);
const webdavNotice = ref<string | null>(null);
const webdavNoticeError = ref(false);
const backupBusy = ref(false);

watch(
  () => [s.data.webdavUrl, s.data.webdavUsername, s.data.webdavPassword],
  () => {
    webdavUrlDraft.value = s.data.webdavUrl || "";
    webdavUsernameDraft.value = s.data.webdavUsername || "";
    webdavPasswordDraft.value = s.data.webdavPassword || "";
  },
);

function todayStamp(): string {
  const now = new Date();
  const y = now.getFullYear();
  const m = String(now.getMonth() + 1).padStart(2, "0");
  const d = String(now.getDate()).padStart(2, "0");
  return `${y}${m}${d}`;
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
    if (res.groupsUpdated) details.push("已同步书架分组");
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

function flushDrafts() {
  void saveWebDavDraft(true);
}

onBeforeUnmount(flushDrafts);

defineExpose({ flushDrafts });
</script>

<template>
  <div class="tab-panel">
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
            class="btn btn-primary check-update-btn"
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
          :class="{
            'is-active':
              webdavUrlDraft.trim().replace(/\/+$/, '') === preset.url.replace(/\/+$/, ''),
          }"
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
        兼容 123云盘、坚果云及标准 WebDAV 服务，自动管理 /QuietRead/ 目录；云端仅同步进度、分组、标注、对话、净化规则与统计，严禁上传任何密钥与本机路径。
      </p>
      <p v-if="webdavNotice" class="update-notice" :class="{ 'is-error': webdavNoticeError }">
        {{ webdavNotice }}
      </p>
    </section>

    <section class="section">
      <h3 class="section-title">本地数据备份与恢复</h3>
      <p class="section-desc">
        导出独立 SQLite 备份文件（含书架、分组、进度、书签、标注、净化规则与常规配置；自动清除所有凭据，不含本地缓存副本）。
      </p>
      <div class="backup-actions">
        <button type="button" class="btn" :disabled="backupBusy" @click="void handleExportBackup()">
          <Download :size="13" :stroke-width="1.6" />
          <span>导出备份</span>
        </button>
        <button type="button" class="btn" :disabled="backupBusy" @click="void handleImportBackup()">
          <Upload :size="13" :stroke-width="1.6" />
          <span>导入恢复</span>
        </button>
      </div>
    </section>
  </div>
</template>
