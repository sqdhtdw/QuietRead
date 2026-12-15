<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from "vue";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { FolderOpen, RefreshCw, X } from "lucide-vue-next";
import { formatApiError } from "@/api/client";
import { scanWatchFolder } from "@/api/provider";
import { providerStore } from "@/stores/provider";
import { settingsStore } from "@/stores/settings";
import { toastStore } from "@/stores/toast";
import type { TomatoBridgeMode, TomatoOutputFormat } from "@/types";

const s = settingsStore.state;

const scanBusy = ref(false);
const watchNotice = ref<string | null>(null);
const watchNoticeError = ref(false);

const serverUrlDraft = ref(s.data.tomatoServerUrl || "http://127.0.0.1:18423");
const passwordDraft = ref(s.data.tomatoPassword || "");
const bridgeTesting = ref(false);
const bridgeNotice = ref<string | null>(null);
const bridgeNoticeError = ref(false);

const opdsUrlDraft = ref(s.data.opdsBaseUrl || "");
const opdsUsernameDraft = ref(s.data.opdsUsername || "");
const opdsPasswordDraft = ref(s.data.opdsPassword || "");
const opdsTesting = ref(false);
const opdsNotice = ref<string | null>(null);
const opdsNoticeError = ref(false);

function syncFromStore() {
  serverUrlDraft.value = s.data.tomatoServerUrl || "http://127.0.0.1:18423";
  passwordDraft.value = s.data.tomatoPassword || "";
  opdsUrlDraft.value = s.data.opdsBaseUrl || "";
  opdsUsernameDraft.value = s.data.opdsUsername || "";
  opdsPasswordDraft.value = s.data.opdsPassword || "";
}

watch(
  () => [
    s.data.tomatoServerUrl,
    s.data.tomatoPassword,
    s.data.opdsBaseUrl,
    s.data.opdsUsername,
    s.data.opdsPassword,
  ],
  syncFromStore,
);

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
  const nextUrl = serverUrlDraft.value.trim().replace(/\/+$/, "") || "http://127.0.0.1:18423";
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
    syncFromStore();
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

function flushDrafts() {
  if (s.data.tomatoBridgeMode === "external") {
    void saveExternalBridgeDraft(true);
  }
  void saveOpdsDraft(true);
}

onBeforeUnmount(flushDrafts);

defineExpose({ flushDrafts });
</script>

<template>
  <div class="tab-panel">
    <section class="section">
      <h3 class="section-title">本地监听目录</h3>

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
    </section>

    <section class="section">
      <h3 class="section-title">番茄下载器桥接</h3>

      <div class="setting-row">
        <div class="setting-label">运行模式</div>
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

    <section class="section">
      <div class="section-head-row">
        <h3 class="section-title">OPDS 电子书库</h3>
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
  </div>
</template>
