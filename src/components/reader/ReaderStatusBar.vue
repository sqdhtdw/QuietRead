<script setup lang="ts">
import { computed } from "vue";
import { ChevronLeft, ChevronRight, PictureInPicture2 } from "lucide-vue-next";
import { formatPercent } from "@/utils/format";
import { isDesktopPlatform } from "@/utils/platform";

const showDesktopMiniAction = isDesktopPlatform();

const props = defineProps<{
  chapterIndex: number;
  totalChapters: number;
  readPercent: number;
  hasPrev: boolean;
  hasNext: boolean;
  paginated?: boolean;
  pageIndex?: number;
  totalPages?: number;
  autoFlipActive?: boolean;
  autoFlipPaused?: boolean;
  autoFlipWaiting?: boolean;
  autoFlipRemainingSec?: number;
  autoFlipProgress?: number;
}>();

const emit = defineEmits<{
  prevChapter: [];
  nextChapter: [];
  toggleMini: [];
}>();

const percentText = computed(() => formatPercent(props.readPercent));
const barWidth = computed(
  () => `${(Math.min(1, Math.max(0, props.readPercent)) * 100).toFixed(2)}%`,
);
const pageText = computed(() => {
  if (!props.paginated) return "";
  const total = Math.max(1, props.totalPages ?? 1);
  const current = Math.min(total, Math.max(1, (props.pageIndex ?? 0) + 1));
  return `第 ${current} / ${total} 页`;
});
const positionText = computed(() =>
  props.totalChapters > 0 ? `${props.chapterIndex + 1} / ${props.totalChapters}` : "0 / 0",
);
const autoFlipText = computed(() => {
  if (!props.paginated || !props.autoFlipActive) return "";
  if (props.autoFlipPaused) return "自动已暂停";
  if (props.autoFlipWaiting) return "即将翻章";
  return `自动 ${props.autoFlipRemainingSec ?? 0}s`;
});
const autoFlipWidth = computed(
  () => `${(Math.min(1, Math.max(0, props.autoFlipProgress ?? 0)) * 100).toFixed(2)}%`,
);
</script>

<template>
  <footer class="status-bar">
    <div
      v-if="paginated && autoFlipActive"
      class="auto-flip-line"
      :style="{ width: autoFlipWidth }"
      aria-hidden="true"
    />

    <div class="status-nav">
      <button
        type="button"
        class="status-btn"
        :disabled="!hasPrev"
        :title="paginated ? '上一章' : '上一章 (←)'"
        @click="emit('prevChapter')"
      >
        <ChevronLeft :size="13" :stroke-width="1.6" />
        <span>上一章</span>
      </button>
      <button
        type="button"
        class="status-btn"
        :disabled="!hasNext"
        :title="paginated ? '下一章' : '下一章 (→)'"
        @click="emit('nextChapter')"
      >
        <span>下一章</span>
        <ChevronRight :size="13" :stroke-width="1.6" />
      </button>
    </div>

    <div class="status-track" aria-hidden="true">
      <div class="status-fill" :style="{ width: barWidth }" />
    </div>

    <div class="status-meta">
      <template v-if="autoFlipText">
        <span class="status-auto">{{ autoFlipText }}</span>
        <span class="status-dot">·</span>
      </template>
      <template v-if="pageText">
        <span>{{ pageText }}</span>
        <span class="status-dot">·</span>
      </template>
      <span>{{ positionText }}</span>
      <span class="status-dot">·</span>
      <span>{{ percentText }}</span>
      <button
        v-if="showDesktopMiniAction"
        type="button"
        class="status-btn status-mini-btn"
        title="摸鱼小窗 (Alt+M)"
        aria-label="进入小窗模式"
        @click="emit('toggleMini')"
      >
        <PictureInPicture2 :size="12" :stroke-width="1.6" />
      </button>
    </div>
  </footer>
</template>

<style scoped>
.status-bar {
  position: relative;
  z-index: var(--z-reader-chrome);
  display: flex;
  align-items: center;
  gap: 16px;
  min-height: calc(32px + var(--safe-bottom));
  padding: 4px calc(18px + var(--safe-right)) calc(4px + var(--safe-bottom))
    calc(18px + var(--safe-left));
  border-top: 1px solid var(--glass-border);
  background-color: var(--glass-bg-reader);
  backdrop-filter: var(--glass-filter);
  -webkit-backdrop-filter: var(--glass-filter);
  color: var(--text-muted);
  font-size: 11.5px;
  flex-shrink: 0;
}

.auto-flip-line {
  position: absolute;
  left: 0;
  top: -1px;
  height: 2px;
  background-color: var(--accent);
  pointer-events: none;
}

.status-nav {
  display: flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
}

.status-btn {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  height: 23px;
  padding: 0 8px;
  border-radius: var(--radius-pill);
  color: var(--text-secondary);
  transition: background-color var(--transition-fast), color var(--transition-fast);
}

.status-btn:hover:not(:disabled) {
  background-color: var(--bg-hover);
  color: var(--text-primary);
}

.status-btn:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}

.status-track {
  flex: 1;
  height: 3px;
  border-radius: var(--radius-pill);
  background-color: var(--bg-surface);
  overflow: hidden;
}

.status-fill {
  height: 100%;
  border-radius: var(--radius-pill);
  background-color: var(--accent);
}

.status-meta {
  display: inline-flex;
  align-items: center;
  flex-shrink: 0;
  font-variant-numeric: tabular-nums;
  color: var(--text-secondary);
}

.status-mini-btn {
  margin-left: 8px;
  padding: 0 6px;
}

.status-auto {
  color: var(--accent);
  font-weight: 500;
}

.status-dot {
  margin: 0 5px;
  color: var(--text-muted);
}

@media (max-width: 639px) {
  .status-bar {
    gap: 8px;
    min-height: calc(40px + var(--safe-bottom));
    padding: 6px calc(12px + var(--safe-right)) calc(6px + var(--safe-bottom))
      calc(12px + var(--safe-left));
    background-color: var(--glass-bg-reader);
    background-color: color-mix(in srgb, var(--bg-reader) 94%, transparent);
  }

  .status-btn {
    height: 28px;
    padding: 0 7px;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .status-mini-btn {
    display: none;
  }
}
</style>
