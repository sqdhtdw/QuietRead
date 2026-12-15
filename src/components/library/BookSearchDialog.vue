<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  BookOpen,
  ChevronDown,
  ChevronUp,
  Copy,
  Download,
  FolderOpen,
  RefreshCw,
  Search,
  Settings,
  X,
} from "lucide-vue-next";
import { formatApiError } from "@/api/client";
import { libraryStore } from "@/stores/library";
import { providerStore } from "@/stores/provider";
import { settingsStore } from "@/stores/settings";
import { toastStore } from "@/stores/toast";
import type { DownloadJob, SearchBookItem } from "@/types";

const RELEASES_URL = "https://github.com/zhongbai2333/Tomato-Novel-Downloader/releases";

const props = defineProps<{
  open: boolean;
  suspended?: boolean;
}>();

const emit = defineEmits<{
  close: [];
  openSettings: [];
  openBook: [bookId: string];
}>();

const p = providerStore.state;
const activeTab = ref<"search" | "jobs">("search");
const expandedKey = ref<string | null>(null);
const searchInputRef = ref<HTMLInputElement | null>(null);

const isOpds = computed(() => p.selectedProviderId === "opds");
const isReady = computed(
  () => Boolean(p.status?.connected && p.status.providerId === p.selectedProviderId),
);
const activeCount = computed(() => providerStore.activeJobCount.value);

function formatWordCount(count: number | null): string {
  if (!count || count <= 0) return "";
  if (count >= 10_000) return `${(count / 10_000).toFixed(1)} 万字`;
  return `${count} 字`;
}

function activeJobLabel(job: DownloadJob): string {
  if (job.state === "importing") return "导入中…";
  if (job.state === "running") {
    return job.percent > 0 ? `下载中 ${job.percent}%` : "下载中…";
  }
  return "排队中";
}

function jobStateLabel(job: DownloadJob): string {
  switch (job.state) {
    case "queued":
      return "排队中";
    case "running":
      return "下载中";
    case "importing":
      return "导入中";
    case "done":
      return "已完成";
    case "failed":
      return "失败";
    case "canceled":
      return "已取消";
  }
}

function isInLibrary(externalSourceKey: string): boolean {
  return libraryStore.hasExternalSourceKey(externalSourceKey);
}

async function copyReleasesUrl() {
  try {
    await navigator.clipboard.writeText(RELEASES_URL);
    toastStore.info("已复制下载器发布页链接");
  } catch {
    toastStore.error("复制失败，请手动选中复制");
  }
}

async function pickLocalDownloaderExe() {
  try {
    const selected = await openDialog({
      title: "选择 Tomato-Novel-Downloader 可执行文件",
      multiple: false,
      directory: false,
      filters: [{ name: "可执行文件", extensions: ["exe"] }],
    });
    if (!selected || Array.isArray(selected)) return;
    const saved = await settingsStore.patch({
      tomatoBridgeMode: "managed",
      tomatoExePath: selected,
    });
    if (saved) {
      const status = await providerStore.refreshStatus();
      if (status?.connected) {
        toastStore.success("本地下载器已连接");
        await nextTick();
        searchInputRef.value?.focus();
      }
    }
  } catch (err) {
    toastStore.error(formatApiError(err, "选择可执行文件失败"));
  }
}

function togglePreview(item: SearchBookItem) {
  const key = item.externalSourceKey;
  if (expandedKey.value === key) {
    expandedKey.value = null;
    return;
  }
  expandedKey.value = key;
  void providerStore.loadPreview(item);
}

async function handleActionClick(item: SearchBookItem) {
  const existingJob = providerStore.findActiveJobBySourceKey(item.externalSourceKey);
  if (existingJob) {
    activeTab.value = "jobs";
    return;
  }
  await providerStore.enqueue({
    providerId: item.providerId,
    bookId: item.bookId,
    title: item.title,
    author: item.author,
    isUpdate: isInLibrary(item.externalSourceKey),
  });
}

function handleOpenImported(job: DownloadJob) {
  if (!job.importedBookId) return;
  emit("close");
  emit("openBook", job.importedBookId);
}

function handleProviderChange() {
  expandedKey.value = null;
  p.status = null;
  p.results = [];
  p.searchedOnce = false;
  p.searchError = null;
  void providerStore.refreshStatus(p.selectedProviderId);
}

function handleGlobalKeyDown(event: KeyboardEvent) {
  if (props.open && !props.suspended && event.key === "Escape") {
    emit("close");
  }
}

async function syncOnOpen() {
  await Promise.all([
    providerStore.initProviders(),
    providerStore.refreshJobs(),
    libraryStore.refreshExternalKeys(),
  ]);
  const status = await providerStore.refreshStatus();
  if (status?.connected && activeTab.value === "search") {
    await nextTick();
    searchInputRef.value?.focus();
  }
}

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      void syncOnOpen();
    } else {
      expandedKey.value = null;
    }
  },
);

watch(
  () => props.suspended,
  (isSuspended, wasSuspended) => {
    if (props.open && wasSuspended && !isSuspended) {
      void providerStore.refreshStatus();
    }
  },
);

onMounted(() => {
  window.addEventListener("keydown", handleGlobalKeyDown);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleGlobalKeyDown);
});
</script>

<template>
  <div v-if="open" class="modal-backdrop" @click.self="emit('close')">
    <section class="modal-card" role="dialog" aria-modal="true" aria-label="搜书与下载">
      <header class="modal-header">
        <div class="header-left">
          <h2 class="modal-title">搜书</h2>
          <div class="tab-group" role="tablist">
            <button
              type="button"
              role="tab"
              class="tab-btn"
              :class="{ 'is-active': activeTab === 'search' }"
              :aria-selected="activeTab === 'search'"
              @click="activeTab = 'search'"
            >
              搜索结果
            </button>
            <button
              type="button"
              role="tab"
              class="tab-btn"
              :class="{ 'is-active': activeTab === 'jobs' }"
              :aria-selected="activeTab === 'jobs'"
              @click="activeTab = 'jobs'"
            >
              下载队列
              <span v-if="p.jobs.length > 0" class="tab-count">
                {{ activeCount > 0 ? activeCount : p.jobs.length }}
              </span>
            </button>
          </div>
        </div>
        <div class="header-right">
          <button
            type="button"
            class="icon-btn"
            title="下载器设置"
            aria-label="下载器设置"
            @click="emit('openSettings')"
          >
            <Settings :size="14" :stroke-width="1.6" />
          </button>
          <button
            type="button"
            class="icon-btn"
            title="关闭 (Esc)"
            aria-label="关闭"
            @click="emit('close')"
          >
            <X :size="15" :stroke-width="1.6" />
          </button>
        </div>
      </header>

      <!-- 搜索视图 -->
      <div v-if="activeTab === 'search'" class="modal-body">
        <div class="search-toolbar">
          <select
            v-model="p.selectedProviderId"
            class="provider-select"
            aria-label="书籍来源"
            @change="handleProviderChange"
          >
            <option v-for="item in p.providers" :key="item.id" :value="item.id">
              {{ item.name }}
            </option>
          </select>
          <div class="search-field">
            <Search :size="13" :stroke-width="1.6" class="search-icon" />
            <input
              ref="searchInputRef"
              v-model="p.keyword"
              type="text"
              class="search-input"
              :placeholder="isOpds ? '输入书名或作者，回车检索 OPDS 书库' : '输入书名、作者或书籍 ID，回车搜索'"
              aria-label="搜索外部书籍"
              :disabled="!isReady || p.searching"
              @keydown.enter.prevent="void providerStore.search()"
            />
          </div>
          <button
            type="button"
            class="btn btn-primary search-submit"
            :disabled="!isReady || p.searching || !p.keyword.trim()"
            @click="void providerStore.search()"
          >
            {{ p.searching ? "搜索中…" : "搜索" }}
          </button>
        </div>

        <div class="list-scroll">
          <!-- 检测中 -->
          <div v-if="p.checkingStatus && !p.status" class="center-state">
            <RefreshCw :size="18" :stroke-width="1.5" class="state-icon is-spinning" />
            <p class="state-desc">{{ isOpds ? "正在连接 OPDS 书库…" : "正在连接本地下载器…" }}</p>
          </div>

          <!-- 未配置或连接失败引导态 -->
          <div v-else-if="!isReady && isOpds" class="guide-box">
            <h3 class="guide-title">
              {{ p.status?.configured ? "无法连接到 OPDS 电子书库" : "尚未配置 OPDS 电子书库" }}
            </h3>
            <p class="guide-desc">
              支持标准 Atom OPDS 书源（如 Calibre、Komga、Kavita 及公开 OPDS 目录），可在系统设置中填写目录地址与可选的 HTTP Basic 账号密码。
            </p>
            <p v-if="p.status?.configured && p.status.message" class="guide-error">
              {{ p.status.message }}
            </p>
            <div class="guide-actions">
              <button type="button" class="btn btn-primary" @click="emit('openSettings')">
                <Settings :size="13" :stroke-width="1.6" />
                <span>前往设置</span>
              </button>
              <button
                v-if="p.status?.configured"
                type="button"
                class="btn"
                :disabled="p.checkingStatus"
                @click="void providerStore.refreshStatus('opds')"
              >
                <RefreshCw :size="13" :stroke-width="1.6" :class="{ 'is-spinning': p.checkingStatus }" />
                <span>重试连接</span>
              </button>
            </div>
          </div>

          <div v-else-if="!isReady" class="guide-box">
            <h3 class="guide-title">
              {{ p.status?.configured ? "无法连接到本地下载器" : "尚未配置本地下载器" }}
            </h3>
            <p class="guide-desc">
              QuietRead 不捆绑第三方程序。请先从官方仓库下载含 Web UI 的完整版
              Tomato-Novel-Downloader，然后选择本机可执行文件，或在设置中填写已运行的 Web 服务地址。
            </p>
            <p v-if="p.status?.configured && p.status.message" class="guide-error">
              {{ p.status.message }}
            </p>
            <div class="link-copy-row">
              <span class="link-text text-ellipsis" :title="RELEASES_URL">{{ RELEASES_URL }}</span>
              <button type="button" class="btn copy-link-btn" @click="void copyReleasesUrl()">
                <Copy :size="13" :stroke-width="1.6" />
                <span>复制链接</span>
              </button>
            </div>
            <div class="guide-actions">
              <button type="button" class="btn btn-primary" @click="void pickLocalDownloaderExe()">
                <FolderOpen :size="13" :stroke-width="1.6" />
                <span>选择本地下载器</span>
              </button>
              <button type="button" class="btn" @click="emit('openSettings')">
                <Settings :size="13" :stroke-width="1.6" />
                <span>前往设置</span>
              </button>
              <button
                v-if="p.status?.configured"
                type="button"
                class="btn"
                :disabled="p.checkingStatus"
                @click="void providerStore.refreshStatus()"
              >
                <RefreshCw :size="13" :stroke-width="1.6" :class="{ 'is-spinning': p.checkingStatus }" />
                <span>重试连接</span>
              </button>
            </div>
          </div>

          <!-- 搜索错误 -->
          <div v-else-if="p.searchError" class="center-state">
            <p class="state-error">{{ p.searchError }}</p>
            <button type="button" class="btn" @click="void providerStore.search()">重新搜索</button>
          </div>

          <!-- 搜索中 -->
          <div v-else-if="p.searching" class="center-state">
            <RefreshCw :size="18" :stroke-width="1.5" class="state-icon is-spinning" />
            <p class="state-desc">正在检索书目…</p>
          </div>

          <!-- 空结果 -->
          <div v-else-if="p.searchedOnce && p.results.length === 0" class="center-state">
            <p class="state-desc">
              {{
                isOpds
                  ? "未找到匹配的 EPUB / TXT 书籍，可尝试更换书名或作者关键词。"
                  : "未找到相关书籍，可尝试更换关键词或输入书籍 ID。"
              }}
            </p>
          </div>

          <!-- 初始静默态（无推荐流/榜单） -->
          <div v-else-if="!p.searchedOnce" class="center-state">
            <p class="state-desc">
              {{ p.status?.message || "输入关键词后按回车开始检索。" }}
            </p>
          </div>

          <!-- 搜索结果极简列表 -->
          <ul v-else class="result-list">
            <li v-for="item in p.results" :key="item.externalSourceKey" class="result-item">
              <div class="result-main">
                <div class="result-info" @click="togglePreview(item)">
                  <div class="result-title-row">
                    <span class="result-title">{{ item.title }}</span>
                    <span v-if="item.statusText" class="meta-tag">{{ item.statusText }}</span>
                    <span v-if="item.category" class="meta-tag">{{ item.category }}</span>
                    <span v-if="item.wordCountText" class="meta-text">{{ item.wordCountText }}</span>
                  </div>
                  <div class="result-sub">
                    <span>{{ item.author || "未知作者" }}</span>
                    <span class="sub-dot">·</span>
                    <span class="mono-id">{{ item.bookId }}</span>
                  </div>
                  <p v-if="item.summary" class="result-summary">{{ item.summary }}</p>
                </div>

                <div class="result-actions">
                  <button
                    type="button"
                    class="icon-btn"
                    :title="expandedKey === item.externalSourceKey ? '收起详情' : '查看详情'"
                    :aria-label="expandedKey === item.externalSourceKey ? '收起详情' : '查看详情'"
                    @click="togglePreview(item)"
                  >
                    <ChevronUp v-if="expandedKey === item.externalSourceKey" :size="14" :stroke-width="1.6" />
                    <ChevronDown v-else :size="14" :stroke-width="1.6" />
                  </button>
                  <button
                    type="button"
                    class="btn action-btn"
                    :class="{
                      'btn-primary':
                        !providerStore.findActiveJobBySourceKey(item.externalSourceKey) &&
                        !isInLibrary(item.externalSourceKey),
                    }"
                    @click="void handleActionClick(item)"
                  >
                    <template v-if="providerStore.findActiveJobBySourceKey(item.externalSourceKey)">
                      <span>
                        {{ activeJobLabel(providerStore.findActiveJobBySourceKey(item.externalSourceKey)!) }}
                      </span>
                    </template>
                    <template v-else-if="isInLibrary(item.externalSourceKey)">
                      <RefreshCw :size="12" :stroke-width="1.6" />
                      <span>更新连载</span>
                    </template>
                    <template v-else>
                      <Download :size="12" :stroke-width="1.6" />
                      <span>下载入库</span>
                    </template>
                  </button>
                </div>
              </div>

              <!-- 按需展开详情预览 -->
              <div v-if="expandedKey === item.externalSourceKey" class="preview-panel">
                <p v-if="p.previewLoadingKey === item.externalSourceKey" class="preview-hint">
                  正在加载目录与简介…
                </p>
                <p v-else-if="p.previewError[item.externalSourceKey]" class="preview-error">
                  {{ p.previewError[item.externalSourceKey] }}
                </p>
                <div v-else-if="p.previews[item.externalSourceKey]" class="preview-content">
                  <img
                    v-if="p.previews[item.externalSourceKey].coverDataUrl"
                    :src="p.previews[item.externalSourceKey].coverDataUrl!"
                    :alt="p.previews[item.externalSourceKey].title"
                    class="preview-cover"
                  />
                  <div class="preview-meta">
                    <div class="preview-facts">
                      <span v-if="p.previews[item.externalSourceKey].chapterCount > 0">
                        共 {{ p.previews[item.externalSourceKey].chapterCount }} 章
                      </span>
                      <span
                        v-else-if="isOpds && p.previews[item.externalSourceKey].readCountText"
                      >
                        格式 {{ p.previews[item.externalSourceKey].readCountText }}
                      </span>
                      <span v-if="p.previews[item.externalSourceKey].wordCount">
                        {{ formatWordCount(p.previews[item.externalSourceKey].wordCount) }}
                      </span>
                      <span v-if="p.previews[item.externalSourceKey].finished !== null">
                        {{ p.previews[item.externalSourceKey].finished ? "已完结" : "连载中" }}
                      </span>
                      <span v-if="p.previews[item.externalSourceKey].score">
                        评分 {{ p.previews[item.externalSourceKey].score?.toFixed(1) }}
                      </span>
                      <span v-if="p.previews[item.externalSourceKey].category">
                        {{ p.previews[item.externalSourceKey].category }}
                      </span>
                    </div>
                    <p v-if="p.previews[item.externalSourceKey].description" class="preview-desc">
                      {{ p.previews[item.externalSourceKey].description }}
                    </p>
                    <p
                      v-if="p.previews[item.externalSourceKey].lastChapterTitle"
                      class="preview-chapter text-ellipsis"
                    >
                      最新章节：{{ p.previews[item.externalSourceKey].lastChapterTitle }}
                    </p>
                    <div
                      v-if="p.previews[item.externalSourceKey].tags.length > 0"
                      class="preview-tags"
                    >
                      <span
                        v-for="tag in p.previews[item.externalSourceKey].tags.slice(0, 6)"
                        :key="tag"
                        class="meta-tag"
                      >
                        {{ tag }}
                      </span>
                    </div>
                  </div>
                </div>
              </div>
            </li>
          </ul>
        </div>
      </div>

      <!-- 下载队列视图 -->
      <div v-else class="modal-body">
        <div class="list-scroll">
          <div v-if="p.jobs.length === 0" class="center-state">
            <p class="state-desc">当前暂无下载任务。</p>
          </div>
          <ul v-else class="job-list">
            <li v-for="job in p.jobs" :key="job.jobId" class="job-item">
              <div class="job-top">
                <div class="job-meta">
                  <span class="result-title text-ellipsis">{{ job.title }}</span>
                  <span class="job-state" :class="`is-${job.state}`">{{ jobStateLabel(job) }}</span>
                </div>
                <div class="job-actions">
                  <button
                    v-if="job.state === 'queued' || job.state === 'running'"
                    type="button"
                    class="btn action-btn"
                    @click="void providerStore.cancelJob(job.jobId)"
                  >
                    取消
                  </button>
                  <button
                    v-else-if="job.state === 'failed' || job.state === 'canceled'"
                    type="button"
                    class="btn action-btn"
                    @click="void providerStore.retryJob(job)"
                  >
                    <RefreshCw :size="12" :stroke-width="1.6" />
                    <span>重试</span>
                  </button>
                  <button
                    v-else-if="job.state === 'done' && job.importedBookId"
                    type="button"
                    class="btn btn-primary action-btn"
                    @click="handleOpenImported(job)"
                  >
                    <BookOpen :size="12" :stroke-width="1.6" />
                    <span>开始阅读</span>
                  </button>
                </div>
              </div>

              <div
                v-if="job.state === 'queued' || job.state === 'running' || job.state === 'importing'"
                class="job-progress-wrap"
              >
                <div class="job-progress-track">
                  <div class="job-progress-fill" :style="{ width: `${job.percent}%` }" />
                </div>
                <span class="job-progress-text">
                  <template v-if="job.chapterTotal > 0">
                    {{ job.savedChapters }} / {{ job.chapterTotal }} 章 · {{ job.percent }}%
                  </template>
                  <template v-else>{{ job.percent }}%</template>
                </span>
              </div>

              <p
                v-if="job.message"
                class="job-message"
                :class="{ 'is-error': job.state === 'failed' }"
              >
                {{ job.message }}
              </p>
            </li>
          </ul>
        </div>
      </div>

      <!-- 底部轻量状态条（搜索 tab 有活跃任务时便捷跳转） -->
      <footer v-if="activeTab === 'search' && activeCount > 0" class="modal-footer">
        <span class="footer-hint">队列中有 {{ activeCount }} 个任务正在进行（按顺序依次下载）</span>
        <button type="button" class="footer-link" @click="activeTab = 'jobs'">查看队列</button>
      </footer>
    </section>
  </div>
</template>

<style scoped>
.modal-backdrop {
  position: fixed;
  inset: 0;
  z-index: 68;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: calc(24px + var(--safe-top)) calc(24px + var(--safe-right))
    calc(24px + var(--safe-bottom)) calc(24px + var(--safe-left));
  background-color: var(--backdrop-dim);
}

.modal-card {
  display: flex;
  flex-direction: column;
  width: 100%;
  max-width: 680px;
  height: 78vh;
  max-height: 620px;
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
  gap: 12px;
  height: 44px;
  padding: 0 10px 0 20px;
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.header-left {
  display: flex;
  align-items: center;
  gap: 16px;
  min-width: 0;
}

.header-right {
  display: flex;
  align-items: center;
  gap: 2px;
}

.modal-title {
  margin: 0;
  font-size: 14px;
  font-weight: 500;
  color: var(--text-primary);
}

.tab-group {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}

.tab-btn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 26px;
  padding: 0 10px;
  border-radius: var(--radius-sm);
  font-size: 12.5px;
  color: var(--text-secondary);
  transition: background-color var(--transition-fast), color var(--transition-fast);
}

.tab-btn:hover {
  background-color: var(--bg-hover);
  color: var(--text-primary);
}

.tab-btn.is-active {
  background-color: var(--bg-active);
  color: var(--text-primary);
  font-weight: 500;
}

.tab-count {
  font-size: 11px;
  color: var(--text-secondary);
  font-variant-numeric: tabular-nums;
}

.modal-body {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
}

.search-toolbar {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 12px 20px;
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.provider-select {
  height: 30px;
  padding: 0 8px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-size: 12.5px;
  flex-shrink: 0;
}

.search-field {
  position: relative;
  display: flex;
  align-items: center;
  flex: 1;
  min-width: 0;
}

.search-icon {
  position: absolute;
  left: 9px;
  color: var(--text-muted);
  pointer-events: none;
}

.search-input {
  width: 100%;
  height: 30px;
  padding: 0 10px 0 28px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-size: 12.5px;
}

.search-input:focus {
  border-color: var(--border-strong);
  background-color: var(--bg-elevated);
}

.search-input:disabled {
  opacity: 0.55;
  cursor: not-allowed;
}

.search-submit {
  flex-shrink: 0;
}

.list-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 0 20px;
}

.center-state {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 10px;
  height: 100%;
  min-height: 220px;
  text-align: center;
}

.state-icon {
  color: var(--text-muted);
}

.state-desc {
  margin: 0;
  font-size: 13px;
  color: var(--text-secondary);
}

.state-error {
  margin: 0;
  max-width: 460px;
  font-size: 12.5px;
  line-height: 1.5;
  color: var(--danger);
}

.guide-box {
  display: flex;
  flex-direction: column;
  gap: 12px;
  max-width: 520px;
  margin: 36px auto;
  padding: 20px 22px;
  border-radius: var(--radius-md);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
}

.guide-title {
  margin: 0;
  font-size: 14px;
  font-weight: 500;
  color: var(--text-primary);
}

.guide-desc {
  margin: 0;
  font-size: 12.5px;
  line-height: 1.6;
  color: var(--text-secondary);
}

.guide-error {
  margin: 0;
  font-size: 12px;
  line-height: 1.5;
  color: var(--danger);
}

.link-copy-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 4px 4px 4px 10px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-elevated);
}

.link-text {
  flex: 1;
  min-width: 0;
  font-family: Consolas, "Cascadia Mono", monospace;
  font-size: 11.5px;
  color: var(--text-secondary);
  user-select: text;
}

.copy-link-btn {
  height: 26px;
  padding: 0 9px;
  font-size: 12px;
  flex-shrink: 0;
}

.guide-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  padding-top: 2px;
}

.result-list,
.job-list {
  list-style: none;
  margin: 0;
  padding: 0;
}

.result-item,
.job-item {
  padding: 13px 0;
  border-bottom: 1px solid var(--border-subtle);
}

.result-item:last-child,
.job-item:last-child {
  border-bottom: none;
}

.result-main {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 14px;
}

.result-info {
  flex: 1;
  min-width: 0;
  cursor: pointer;
}

.result-title-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.result-title {
  font-size: 13.5px;
  font-weight: 500;
  color: var(--text-primary);
}

.meta-tag {
  display: inline-flex;
  align-items: center;
  height: 18px;
  padding: 0 6px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  font-size: 11px;
  color: var(--text-secondary);
}

.meta-text {
  font-size: 11.5px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.result-sub {
  display: flex;
  align-items: center;
  gap: 5px;
  margin-top: 3px;
  font-size: 12px;
  color: var(--text-secondary);
}

.sub-dot {
  color: var(--text-muted);
}

.mono-id {
  font-family: Consolas, "Cascadia Mono", monospace;
  font-size: 11px;
  color: var(--text-muted);
}

.result-summary {
  margin: 6px 0 0;
  font-size: 12px;
  line-height: 1.55;
  color: var(--text-muted);
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}

.result-actions {
  display: flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
}

.action-btn {
  height: 27px;
  padding: 0 10px;
  font-size: 12px;
}

.preview-panel {
  margin-top: 10px;
  padding: 12px 14px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
}

.preview-hint {
  margin: 0;
  font-size: 12px;
  color: var(--text-muted);
}

.preview-error {
  margin: 0;
  font-size: 12px;
  color: var(--danger);
}

.preview-content {
  display: flex;
  gap: 14px;
}

.preview-cover {
  width: 66px;
  height: 88px;
  object-fit: cover;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.preview-meta {
  display: flex;
  flex-direction: column;
  gap: 6px;
  flex: 1;
  min-width: 0;
}

.preview-facts {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
  font-size: 11.5px;
  color: var(--text-secondary);
  font-variant-numeric: tabular-nums;
}

.preview-desc {
  margin: 0;
  font-size: 12px;
  line-height: 1.6;
  color: var(--text-primary);
  white-space: pre-wrap;
  word-break: break-word;
  max-height: 120px;
  overflow-y: auto;
  user-select: text;
}

.preview-chapter {
  margin: 0;
  font-size: 11.5px;
  color: var(--text-secondary);
}

.preview-tags {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
}

.job-item {
  display: flex;
  flex-direction: column;
  gap: 7px;
}

.job-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.job-meta {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.job-state {
  font-size: 11px;
  padding: 1px 6px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  color: var(--text-secondary);
  flex-shrink: 0;
}

.job-state.is-failed {
  color: var(--danger);
}

.job-actions {
  flex-shrink: 0;
}

.job-progress-wrap {
  display: flex;
  align-items: center;
  gap: 10px;
}

.job-progress-track {
  flex: 1;
  height: 3px;
  border-radius: 2px;
  background-color: var(--bg-surface);
  overflow: hidden;
}

.job-progress-fill {
  height: 100%;
  background-color: var(--accent);
  transition: width 160ms ease;
}

.job-progress-text {
  font-size: 11.5px;
  color: var(--text-secondary);
  font-variant-numeric: tabular-nums;
  flex-shrink: 0;
}

.job-message {
  margin: 0;
  font-size: 12px;
  line-height: 1.45;
  color: var(--text-muted);
}

.job-message.is-error {
  color: var(--danger);
}

.modal-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  height: 36px;
  padding: 0 20px;
  border-top: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  flex-shrink: 0;
}

.footer-hint {
  font-size: 12px;
  color: var(--text-secondary);
}

.footer-link {
  font-size: 12px;
  color: var(--text-primary);
  text-decoration: underline;
  text-underline-offset: 2px;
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

@media (max-width: 639px) {
  .modal-backdrop {
    padding: 0;
  }

  .modal-card {
    max-width: none;
    height: 100%;
    max-height: none;
    border: none;
    border-radius: 0;
  }

  .modal-header {
    height: auto;
    min-height: calc(46px + var(--safe-top));
    padding: calc(var(--safe-top) + 4px) calc(10px + var(--safe-right)) 6px
      calc(14px + var(--safe-left));
  }

  .header-left {
    gap: 10px;
  }

  .search-toolbar {
    flex-wrap: wrap;
    padding: 10px calc(14px + var(--safe-right)) 10px calc(14px + var(--safe-left));
  }

  .provider-select {
    width: 100%;
    height: 36px;
    font-size: 16px;
  }

  .search-input {
    height: 36px;
    font-size: 16px;
  }

  .search-submit {
    height: 36px;
  }

  .list-scroll {
    padding: 0 calc(14px + var(--safe-right)) calc(18px + var(--safe-bottom))
      calc(14px + var(--safe-left));
  }

  .result-main,
  .job-top {
    flex-direction: column;
    align-items: stretch;
    gap: 10px;
  }

  .result-actions,
  .job-actions {
    justify-content: flex-end;
  }

  .modal-footer {
    height: auto;
    min-height: calc(36px + var(--safe-bottom));
    padding: 8px calc(14px + var(--safe-right)) calc(8px + var(--safe-bottom))
      calc(14px + var(--safe-left));
  }
}
</style>
