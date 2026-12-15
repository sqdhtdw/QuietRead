<script setup lang="ts">
import { Minus, Pause, Play, Plus, X } from "lucide-vue-next";

defineProps<{
  visible: boolean;
  paused: boolean;
  isPaginated: boolean;
  scrollSpeed: number;
  flipIntervalSec: number;
  flipRemainingSec: number;
  waitingNextChapter: boolean;
}>();

const emit = defineEmits<{
  togglePause: [];
  stop: [];
  decrease: [];
  increase: [];
}>();
</script>

<template>
  <Transition name="auto-bar">
    <div
      v-if="visible"
      class="auto-read-bar"
      data-reader-overlay
      role="region"
      aria-label="自动阅读控制"
      @click.stop
    >
      <span class="bar-label">
        {{ paused ? "已暂停" : waitingNextChapter ? "即将切章" : isPaginated ? "定时翻页" : "自动滚屏" }}
      </span>

      <span class="bar-sep" aria-hidden="true" />

      <div class="bar-stepper">
        <button
          type="button"
          class="bar-icon-btn"
          :title="isPaginated ? '缩短间隔 (↓)' : '降低速度 (↓)'"
          :aria-label="isPaginated ? '缩短翻页间隔' : '降低滚屏速度'"
          :disabled="isPaginated ? flipIntervalSec <= 2 : scrollSpeed <= 15"
          @click="emit('decrease')"
        >
          <Minus :size="13" :stroke-width="1.6" />
        </button>
        <span class="bar-value">
          <template v-if="isPaginated">
            {{ flipIntervalSec }}s<span v-if="!paused && !waitingNextChapter" class="bar-sub"> ({{ flipRemainingSec }}s)</span>
          </template>
          <template v-else>{{ Math.round(scrollSpeed) }} px/s</template>
        </span>
        <button
          type="button"
          class="bar-icon-btn"
          :title="isPaginated ? '增加间隔 (↑)' : '提高速度 (↑)'"
          :aria-label="isPaginated ? '增加翻页间隔' : '提高滚屏速度'"
          :disabled="isPaginated ? flipIntervalSec >= 60 : scrollSpeed >= 240"
          @click="emit('increase')"
        >
          <Plus :size="13" :stroke-width="1.6" />
        </button>
      </div>

      <span class="bar-sep" aria-hidden="true" />

      <button
        type="button"
        class="bar-icon-btn"
        :title="paused ? '继续 (Space)' : '暂停 (Space)'"
        :aria-label="paused ? '继续自动阅读' : '暂停自动阅读'"
        @click="emit('togglePause')"
      >
        <Play v-if="paused" :size="13" :stroke-width="1.7" />
        <Pause v-else :size="13" :stroke-width="1.7" />
      </button>
      <button
        type="button"
        class="bar-icon-btn"
        title="关闭自动阅读"
        aria-label="关闭自动阅读"
        @click="emit('stop')"
      >
        <X :size="13" :stroke-width="1.7" />
      </button>
    </div>
  </Transition>
</template>

<style scoped>
.auto-read-bar {
  position: absolute;
  left: 50%;
  bottom: calc(16px + var(--safe-bottom));
  z-index: var(--z-reader-chrome);
  transform: translate(-50%, 0);
  display: inline-flex;
  align-items: center;
  gap: 8px;
  max-width: calc(100% - 24px - var(--safe-left) - var(--safe-right));
  height: 36px;
  padding: 0 10px 0 14px;
  border: 1px solid var(--glass-border);
  border-radius: var(--radius-pill);
  background-color: var(--glass-bg-reader);
  backdrop-filter: var(--glass-filter);
  -webkit-backdrop-filter: var(--glass-filter);
  box-shadow: var(--shadow-float), var(--glass-inner-border);
  overflow: hidden;
  color: var(--text-primary);
  font-family: var(--font-ui);
  font-size: 12px;
  white-space: nowrap;
  user-select: none;
  transition: opacity 150ms ease, transform 150ms ease;
}

.bar-label {
  font-weight: 500;
  color: var(--text-secondary);
}

.bar-sep {
  width: 1px;
  height: 14px;
  background-color: var(--border-subtle);
}

.bar-stepper {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}

.bar-value {
  min-width: 64px;
  text-align: center;
  font-weight: 500;
  font-variant-numeric: tabular-nums;
  color: var(--text-primary);
}

.bar-sub {
  color: var(--text-muted);
}

.bar-icon-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  border-radius: var(--radius-pill);
  color: var(--text-secondary);
  transition: background-color var(--transition-fast), color var(--transition-fast);
}

.bar-icon-btn:hover:not(:disabled) {
  background-color: var(--bg-hover);
  color: var(--text-primary);
}

.bar-icon-btn:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}

.auto-bar-enter-from,
.auto-bar-leave-to {
  opacity: 0;
  transform: translate(-50%, 6px);
}
</style>
