<script setup lang="ts">
import { computed } from "vue";
import { ChevronLeft, ChevronRight } from "lucide-vue-next";
import { formatPercent } from "@/utils/format";

const props = defineProps<{
  chapterIndex: number;
  totalChapters: number;
  readPercent: number;
  hasPrev: boolean;
  hasNext: boolean;
}>();

const emit = defineEmits<{
  prevChapter: [];
  nextChapter: [];
}>();

const percentText = computed(() => formatPercent(props.readPercent));
const barWidth = computed(
  () => `${(Math.min(1, Math.max(0, props.readPercent)) * 100).toFixed(2)}%`,
);
const positionText = computed(() =>
  props.totalChapters > 0 ? `${props.chapterIndex + 1} / ${props.totalChapters}` : "0 / 0",
);
</script>

<template>
  <footer class="status-bar">
    <div class="status-nav">
      <button
        type="button"
        class="status-btn"
        :disabled="!hasPrev"
        title="上一章 (←)"
        @click="emit('prevChapter')"
      >
        <ChevronLeft :size="13" :stroke-width="1.6" />
        <span>上一章</span>
      </button>
      <button
        type="button"
        class="status-btn"
        :disabled="!hasNext"
        title="下一章 (→)"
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
      <span>{{ positionText }}</span>
      <span class="status-dot">·</span>
      <span>{{ percentText }}</span>
    </div>
  </footer>
</template>

<style scoped>
.status-bar {
  display: flex;
  align-items: center;
  gap: 16px;
  height: 28px;
  padding: 0 16px;
  border-top: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  color: var(--text-muted);
  font-size: 11.5px;
  flex-shrink: 0;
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
  height: 22px;
  padding: 0 6px;
  border-radius: 3px;
  color: var(--text-secondary);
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
  height: 2px;
  background-color: var(--border-subtle);
  overflow: hidden;
}

.status-fill {
  height: 100%;
  background-color: var(--accent);
}

.status-meta {
  flex-shrink: 0;
  font-variant-numeric: tabular-nums;
  color: var(--text-secondary);
}

.status-dot {
  margin: 0 5px;
  color: var(--text-muted);
}
</style>
