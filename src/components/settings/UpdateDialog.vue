<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted } from "vue";
import { ArrowRight, Download, X } from "lucide-vue-next";
import { updaterStore } from "@/stores/updater";
import { formatFileSize } from "@/utils/format";
import { parseReleaseNotes } from "@/utils/releaseNotes";

const u = updaterStore.state;
const noteBlocks = computed(() => parseReleaseNotes(u.body));

const isBusy = computed(() => u.phase === "downloading" || u.phase === "installing");

const progressLabel = computed(() => {
  if (u.phase === "installing") {
    return "正在安装更新并准备重启…";
  }
  if (u.totalBytes !== null) {
    return `正在下载更新（${formatFileSize(u.downloadedBytes)} / ${formatFileSize(u.totalBytes)}）`;
  }
  if (u.downloadedBytes > 0) {
    return `正在下载更新（已下载 ${formatFileSize(u.downloadedBytes)}）`;
  }
  return "正在连接更新服务器…";
});

const percentText = computed(() => {
  if (u.phase === "installing") return "100%";
  if (u.progressPercent !== null) return `${u.progressPercent}%`;
  return "下载中";
});

const primaryLabel = computed(() => {
  if (u.phase === "downloading") return "下载中…";
  if (u.phase === "installing") return "正在安装…";
  if (u.phase === "error") return "重试更新";
  return "立即更新";
});

function handleBackdropClick() {
  if (!isBusy.value) {
    updaterStore.dismissDialog();
  }
}

function handleGlobalKeyDown(event: KeyboardEvent) {
  if (!u.dialogOpen || event.key !== "Escape") return;
  // 拦截冒泡，下载期禁止关闭，平时仅关闭最顶层更新弹窗
  event.preventDefault();
  event.stopPropagation();
  if (!isBusy.value) {
    updaterStore.dismissDialog();
  }
}

onMounted(() => {
  window.addEventListener("keydown", handleGlobalKeyDown, true);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleGlobalKeyDown, true);
});
</script>

<template>
  <div v-if="u.dialogOpen" class="update-backdrop" @click.self="handleBackdropClick">
    <section class="update-card" role="dialog" aria-modal="true" aria-label="发现新版本">
      <header class="update-header">
        <h2 class="update-title">发现新版本</h2>
        <button
          type="button"
          class="icon-btn"
          :disabled="isBusy"
          :title="isBusy ? '更新进行中，请稍候' : '稍后再说 (Esc)'"
          aria-label="关闭"
          @click="updaterStore.dismissDialog()"
        >
          <X :size="15" :stroke-width="1.6" />
        </button>
      </header>

      <div class="update-body">
        <div class="version-bar">
          <span class="version-chip">v{{ u.currentVersion }}</span>
          <ArrowRight :size="13" :stroke-width="1.6" class="version-arrow" />
          <span class="version-chip is-target">v{{ u.version }}</span>
        </div>

        <div class="notes-block">
          <div class="notes-label">更新说明</div>
          <div class="notes-content">
            <template v-for="(block, idx) in noteBlocks" :key="idx">
              <div v-if="block.kind === 'heading'" class="note-heading">{{ block.text }}</div>
              <div
                v-else-if="block.kind === 'bullet'"
                class="note-bullet"
                :style="{ paddingLeft: `${12 + block.indent * 14}px` }"
              >
                <span class="note-dot" aria-hidden="true" />
                <span>{{ block.text }}</span>
              </div>
              <p v-else class="note-paragraph">{{ block.text }}</p>
            </template>
          </div>
        </div>

        <div v-if="isBusy" class="progress-block" aria-live="polite">
          <div class="progress-meta">
            <span class="progress-label">{{ progressLabel }}</span>
            <span class="progress-percent">{{ percentText }}</span>
          </div>
          <div
            class="progress-track"
            role="progressbar"
            :aria-valuenow="u.progressPercent ?? undefined"
            aria-valuemin="0"
            aria-valuemax="100"
          >
            <div
              class="progress-fill"
              :class="{ 'is-indeterminate': u.phase === 'downloading' && u.progressPercent === null }"
              :style="
                u.progressPercent !== null ? { width: `${u.progressPercent}%` } : undefined
              "
            />
          </div>
        </div>

        <p v-if="u.phase === 'error' && u.errorMessage" class="update-error">
          {{ u.errorMessage }}
        </p>
      </div>

      <footer class="update-footer">
        <button
          type="button"
          class="skip-btn"
          :disabled="isBusy"
          @click="void updaterStore.skipCurrentVersion()"
        >
          跳过此版本
        </button>

        <div class="footer-actions">
          <button
            type="button"
            class="btn"
            :disabled="isBusy"
            @click="updaterStore.dismissDialog()"
          >
            稍后再说
          </button>
          <button
            type="button"
            class="btn btn-primary"
            :disabled="isBusy"
            @click="void updaterStore.installUpdate()"
          >
            <Download :size="13" :stroke-width="1.6" />
            <span>{{ primaryLabel }}</span>
          </button>
        </div>
      </footer>
    </section>
  </div>
</template>

<style scoped>
.update-backdrop {
  position: fixed;
  inset: 0;
  z-index: 72;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 24px;
  background-color: var(--backdrop-dim);
}

.update-card {
  display: flex;
  flex-direction: column;
  width: 100%;
  max-width: 456px;
  max-height: 82vh;
  border-radius: var(--radius-lg);
  border: 1px solid var(--glass-border);
  background-color: var(--glass-bg-elevated);
  backdrop-filter: var(--glass-filter);
  -webkit-backdrop-filter: var(--glass-filter);
  box-shadow: var(--shadow-modal), var(--glass-inner-border);
  overflow: hidden;
}

.update-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  height: 44px;
  padding: 0 10px 0 20px;
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.update-title {
  margin: 0;
  font-size: 14px;
  font-weight: 500;
  color: var(--text-primary);
}

.update-body {
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 18px 20px;
  min-height: 0;
  overflow-y: auto;
}

.version-bar {
  display: flex;
  align-items: center;
  gap: 8px;
}

.version-chip {
  display: inline-flex;
  align-items: center;
  height: 24px;
  padding: 0 8px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  color: var(--text-secondary);
  font-family: Consolas, "Cascadia Mono", monospace;
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}

.version-chip.is-target {
  border-color: var(--border-strong);
  background-color: var(--bg-surface);
  color: var(--text-primary);
  font-weight: 500;
}

.version-arrow {
  color: var(--text-muted);
  flex-shrink: 0;
}

.notes-block {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.notes-label {
  font-size: 12px;
  color: var(--text-secondary);
}

.notes-content {
  display: flex;
  flex-direction: column;
  gap: 5px;
  max-height: 220px;
  overflow-y: auto;
  padding: 12px 14px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-size: 12.5px;
  line-height: 1.6;
  word-break: break-word;
  user-select: text;
}

.note-heading {
  margin-top: 6px;
  font-size: 12.5px;
  font-weight: 600;
  color: var(--text-primary);
}

.note-heading:first-child {
  margin-top: 0;
}

.note-bullet {
  position: relative;
  color: var(--text-primary);
}

.note-dot {
  position: absolute;
  left: 3px;
  top: 0.62em;
  width: 4px;
  height: 4px;
  border-radius: 50%;
  background-color: var(--text-muted);
}

.note-paragraph {
  margin: 0;
  color: var(--text-secondary);
}

.progress-block {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.progress-meta {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  font-size: 12px;
}

.progress-label {
  color: var(--text-secondary);
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.progress-percent {
  color: var(--text-primary);
  font-variant-numeric: tabular-nums;
  flex-shrink: 0;
}

.progress-track {
  position: relative;
  width: 100%;
  height: 4px;
  border-radius: 2px;
  background-color: var(--bg-surface);
  overflow: hidden;
}

.progress-fill {
  height: 100%;
  background-color: var(--accent);
  transition: width 160ms ease;
}

.progress-fill.is-indeterminate {
  width: 36%;
  transition: none;
  animation: progress-slide 1.2s ease-in-out infinite;
}

@keyframes progress-slide {
  0% {
    transform: translateX(-100%);
  }
  100% {
    transform: translateX(300%);
  }
}

.update-error {
  margin: 0;
  font-size: 12px;
  line-height: 1.5;
  color: var(--danger);
}

.update-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 12px 20px 14px;
  border-top: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.footer-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}

.skip-btn {
  padding: 4px 2px;
  font-size: 12px;
  color: var(--text-muted);
  transition: color var(--transition-fast);
}

.skip-btn:hover:not(:disabled) {
  color: var(--text-primary);
}

.skip-btn:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}
</style>
