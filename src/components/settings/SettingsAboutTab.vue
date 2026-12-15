<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { Copy, FolderOpen, RefreshCw, ScanSearch, Trash2 } from "lucide-vue-next";
import { formatApiError } from "@/api/client";
import {
  cleanRedundantCache,
  getAppInfo,
  openDataDir,
  scanRedundantCache,
} from "@/api/system";
import { toastStore } from "@/stores/toast";
import { updaterStore } from "@/stores/updater";
import type { AppInfo, RedundantCacheScanResult } from "@/types";
import { formatFileSize } from "@/utils/format";

const SHORTCUT_ITEMS: { keys: string; desc: string }[] = [
  { keys: "← / →", desc: "滚动模式切章；翻页模式上 / 下一页" },
  { keys: "Space / Shift+Space", desc: "向下 / 向上翻屏（自动阅读态为暂停 / 继续）" },
  { keys: "A", desc: "开启 / 暂停自动阅读（滚屏或定时翻页）" },
  { keys: "↑ / ↓", desc: "自动阅读态微调滚屏速度或翻页间隔" },
  { keys: "Alt + M", desc: "进入 / 退出摸鱼小窗模式" },
  { keys: "I", desc: "打开 / 收起 AI 阅读小助手抽屉" },
  { keys: "Ctrl + T", desc: "切换章节目录抽屉" },
  { keys: "Ctrl + F", desc: "打开书内全文检索抽屉" },
  { keys: "Ctrl + B", desc: "在当前阅读位置添加书签" },
  { keys: "Ctrl + ,", desc: "切换排版与纸张主题面板" },
  { keys: "F11 / Esc", desc: "切换全屏阅读 / 依次收起浮层与抽屉" },
];

const u = updaterStore.state;
const appInfo = ref<AppInfo | null>(null);
const infoLoading = ref(false);
const scanningCache = ref(false);
const cleaningCache = ref(false);
const scanResult = ref<RedundantCacheScanResult | null>(null);
const cacheNotice = ref("");

const redundantTotalCount = computed(() => {
  if (!scanResult.value) return 0;
  return scanResult.value.orphanCoverCount + scanResult.value.redundantCacheCount;
});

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

async function handleScanCache() {
  if (scanningCache.value || cleaningCache.value) return;
  scanningCache.value = true;
  cacheNotice.value = "";
  try {
    const res = await scanRedundantCache();
    const total = res.orphanCoverCount + res.redundantCacheCount;
    if (total === 0) {
      scanResult.value = null;
      cacheNotice.value =
        res.skippedRecentCount > 0
          ? `未发现可清理的孤立封面或冗余缓存（已保护 ${res.skippedRecentCount} 个 1 分钟内修改的文件）`
          : "当前目录整洁，未发现孤立封面或冗余缓存";
    } else {
      scanResult.value = res;
    }
  } catch (err) {
    toastStore.error(formatApiError(err, "扫描冗余缓存失败"));
  } finally {
    scanningCache.value = false;
  }
}

async function handleCleanCache() {
  if (cleaningCache.value || scanningCache.value) return;
  cleaningCache.value = true;
  try {
    const res = await cleanRedundantCache();
    const removedTotal = res.removedCoverCount + res.removedCacheCount;
    scanResult.value = null;
    await loadInfo();

    if (removedTotal > 0) {
      const parts: string[] = [];
      if (res.removedCoverCount > 0) parts.push(`孤立封面 ${res.removedCoverCount} 个`);
      if (res.removedCacheCount > 0) parts.push(`冗余缓存 ${res.removedCacheCount} 个`);
      const summary = `已清理${parts.join("、")}，释放 ${formatFileSize(res.freedBytes)}`;
      cacheNotice.value =
        res.failedCount > 0 ? `${summary}（${res.failedCount} 个文件暂被占用未删除）` : summary;
      toastStore.success(summary);
    } else if (res.failedCount > 0) {
      cacheNotice.value = `有 ${res.failedCount} 个文件暂被占用，未能清理`;
      toastStore.error(cacheNotice.value);
    } else {
      cacheNotice.value = "未发现需要清理的冗余文件";
    }
  } catch (err) {
    toastStore.error(formatApiError(err, "清理冗余缓存失败"));
  } finally {
    cleaningCache.value = false;
  }
}

function dismissScanResult() {
  scanResult.value = null;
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

async function handleOpenDataDir() {
  try {
    await openDataDir();
  } catch (err) {
    toastStore.error(formatApiError(err, "打开数据目录失败"));
  }
}

onMounted(() => {
  void loadInfo();
});

defineExpose({ reloadInfo: loadInfo });
</script>

<template>
  <div class="tab-panel">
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
          <div class="version-inline">
            <span class="info-key">缓存与封面</span>
            <span class="info-val">{{ formatFileSize(appInfo.cacheSizeBytes) }}</span>
          </div>
          <button
            type="button"
            class="btn check-update-btn"
            :disabled="scanningCache || cleaningCache"
            @click="void handleScanCache()"
          >
            <ScanSearch :size="13" :stroke-width="1.6" />
            <span>{{ scanningCache ? "扫描中…" : "扫描冗余缓存" }}</span>
          </button>
        </div>
        <div v-if="scanResult && redundantTotalCount > 0" class="cache-clean-box">
          <div class="cache-clean-grid">
            <div class="cache-clean-row">
              <span class="cache-clean-label">孤立封面</span>
              <span class="cache-clean-val">
                {{ scanResult.orphanCoverCount }} 个 · {{ formatFileSize(scanResult.orphanCoverBytes) }}
              </span>
            </div>
            <div class="cache-clean-row">
              <span class="cache-clean-label">冗余缓存</span>
              <span class="cache-clean-val">
                {{ scanResult.redundantCacheCount }} 个 · {{ formatFileSize(scanResult.redundantCacheBytes) }}
              </span>
            </div>
            <div class="cache-clean-row is-total">
              <span class="cache-clean-label">预计可释放</span>
              <span class="cache-clean-val">{{ formatFileSize(scanResult.totalReclaimableBytes) }}</span>
            </div>
          </div>
          <p v-if="scanResult.skippedRecentCount > 0" class="cache-clean-hint">
            已自动跳过 {{ scanResult.skippedRecentCount }} 个 1 分钟内修改的文件，不触碰数据库与外部源文件。
          </p>
          <div class="cache-clean-actions">
            <button
              type="button"
              class="btn check-update-btn"
              :disabled="cleaningCache"
              @click="dismissScanResult"
            >
              取消
            </button>
            <button
              type="button"
              class="btn btn-danger check-update-btn"
              :disabled="cleaningCache"
              @click="void handleCleanCache()"
            >
              <Trash2 :size="13" :stroke-width="1.6" />
              <span>{{ cleaningCache ? "清理中…" : "确认清理" }}</span>
            </button>
          </div>
        </div>
        <p v-else-if="cacheNotice" class="update-notice">
          {{ cacheNotice }}
        </p>
        <div class="info-path-row">
          <span class="info-key">应用数据目录</span>
          <div class="path-picker-row">
            <div class="info-path-box path-grow">
              <span class="info-path text-ellipsis" :title="appInfo.dataDir">{{ appInfo.dataDir }}</span>
              <button
                type="button"
                class="icon-btn copy-btn"
                title="复制路径"
                aria-label="复制数据目录路径"
                @click="void copyDataDir()"
              >
                <Copy :size="13" :stroke-width="1.6" />
              </button>
            </div>
            <button
              type="button"
              class="btn compact-btn"
              title="在文件资源管理器中打开"
              @click="void handleOpenDataDir()"
            >
              <FolderOpen :size="13" :stroke-width="1.6" />
              <span>打开目录</span>
            </button>
          </div>
        </div>
      </div>
    </section>

    <section class="section">
      <h3 class="section-title">阅读快捷键速查</h3>
      <div class="shortcut-list">
        <div v-for="item in SHORTCUT_ITEMS" :key="item.keys" class="shortcut-item">
          <kbd class="shortcut-kbd">{{ item.keys }}</kbd>
          <span class="shortcut-desc">{{ item.desc }}</span>
        </div>
      </div>
    </section>
  </div>
</template>

<style scoped>
.cache-clean-box {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px 14px;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  background-color: var(--bg-page);
}

.cache-clean-grid {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.cache-clean-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  font-size: 12px;
}

.cache-clean-row.is-total {
  padding-top: 6px;
  border-top: 1px solid var(--border-subtle);
  font-weight: 600;
}

.cache-clean-label {
  color: var(--text-secondary);
}

.cache-clean-val {
  color: var(--text-primary);
  font-variant-numeric: tabular-nums;
}

.cache-clean-hint {
  margin: 0;
  font-size: 11.5px;
  line-height: 1.5;
  color: var(--text-muted);
}

.cache-clean-actions {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 8px;
  padding-top: 2px;
}

.shortcut-list {
  display: flex;
  flex-direction: column;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  background-color: var(--bg-page);
  overflow: hidden;
}

.shortcut-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 8px 12px;
  font-size: 12px;
}

.shortcut-item + .shortcut-item {
  border-top: 1px solid var(--border-subtle);
}

.shortcut-kbd {
  flex-shrink: 0;
  padding: 2px 7px;
  border-radius: var(--radius-xs);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-elevated);
  box-shadow: 0 1px 0 var(--border-subtle);
  color: var(--text-primary);
  font-family: Consolas, "Cascadia Mono", monospace;
  font-size: 11px;
  font-variant-numeric: tabular-nums;
}

.shortcut-desc {
  color: var(--text-secondary);
  text-align: right;
}
</style>
