<script setup lang="ts">
import { onMounted, ref } from "vue";
import { Copy, FolderOpen, RefreshCw } from "lucide-vue-next";
import { formatApiError } from "@/api/client";
import { getAppInfo, openDataDir } from "@/api/system";
import { toastStore } from "@/stores/toast";
import { updaterStore } from "@/stores/updater";
import type { AppInfo } from "@/types";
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
          <span class="info-key">缓存与封面</span>
          <span class="info-val">{{ formatFileSize(appInfo.cacheSizeBytes) }}</span>
        </div>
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
.shortcut-list {
  display: flex;
  flex-direction: column;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  background-color: var(--bg-page);
}

.shortcut-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 7px 10px;
  font-size: 12px;
}

.shortcut-item + .shortcut-item {
  border-top: 1px solid var(--border-subtle);
}

.shortcut-kbd {
  flex-shrink: 0;
  padding: 1px 6px;
  border-radius: 3px;
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-surface);
  color: var(--text-primary);
  font-family: Consolas, "Cascadia Mono", monospace;
  font-size: 11px;
}

.shortcut-desc {
  color: var(--text-secondary);
  text-align: right;
}
</style>
