<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { X } from "lucide-vue-next";
import { formatApiError } from "@/api/client";
import { getReadingStats } from "@/api/reader";
import type { DailyReadingStat, ReadingStatsSummary } from "@/types";

const CHART_WIDTH = 560;
const CHART_HEIGHT = 156;
const PAD_TOP = 16;
const PAD_BOTTOM = 26;
const PAD_X = 10;
const PLOT_HEIGHT = CHART_HEIGHT - PAD_TOP - PAD_BOTTOM;

const props = defineProps<{
  open: boolean;
}>();

const emit = defineEmits<{
  close: [];
}>();

const loading = ref(false);
const errorText = ref<string | null>(null);
const stats = ref<ReadingStatsSummary | null>(null);
const hoveredIndex = ref<number | null>(null);

function formatDuration(totalSeconds: number): string {
  const safe = Math.max(0, Math.floor(totalSeconds));
  if (safe === 0) return "0 分钟";
  if (safe < 60) return "< 1 分钟";
  const totalMinutes = Math.floor(safe / 60);
  const hours = Math.floor(totalMinutes / 60);
  const minutes = totalMinutes % 60;
  if (hours === 0) return `${totalMinutes} 分钟`;
  if (minutes === 0) return `${hours} 小时`;
  return `${hours} 小时 ${minutes} 分`;
}

function formatShortDate(isoDate: string): string {
  return isoDate.length >= 10 ? isoDate.slice(5) : isoDate;
}

const days = computed<DailyReadingStat[]>(() => stats.value?.last14Days ?? []);
const maxSeconds = computed(() => {
  let max = 0;
  for (const item of days.value) {
    if (item.durationSeconds > max) max = item.durationSeconds;
  }
  return max;
});

const maxAxisLabel = computed(() => {
  if (maxSeconds.value <= 0) return "";
  const mins = Math.max(1, Math.ceil(maxSeconds.value / 60));
  return `峰值 ${mins} 分钟`;
});

const bars = computed(() => {
  const list = days.value;
  if (list.length === 0) return [];
  const step = (CHART_WIDTH - PAD_X * 2) / list.length;
  const barWidth = Math.max(14, Math.floor(step * 0.56));
  const peak = Math.max(60, maxSeconds.value);
  const baselineY = PAD_TOP + PLOT_HEIGHT;

  return list.map((item, idx) => {
    const slotX = PAD_X + idx * step;
    const x = slotX + (step - barWidth) / 2;
    const rawHeight = item.durationSeconds > 0 ? (item.durationSeconds / peak) * PLOT_HEIGHT : 0;
    const height = item.durationSeconds > 0 ? Math.max(4, Math.round(rawHeight)) : 2;
    const y = baselineY - height;
    const showLabel = idx === 0 || idx === list.length - 1 || idx % 2 === 1;
    return {
      item,
      idx,
      slotX,
      slotWidth: step,
      x,
      y,
      barWidth,
      height,
      centerX: slotX + step / 2,
      label: formatShortDate(item.date),
      showLabel,
      isToday: idx === list.length - 1,
      hasData: item.durationSeconds > 0,
    };
  });
});

const focusedSummary = computed(() => {
  const list = days.value;
  if (list.length === 0) return "";
  const idx = hoveredIndex.value;
  if (idx === null || !list[idx]) {
    return maxAxisLabel.value || "近 14 天暂无阅读记录";
  }
  const target = list[idx];
  const chapterPart = target.chaptersRead > 0 ? ` · ${target.chaptersRead} 章` : "";
  return `${target.date} · ${formatDuration(target.durationSeconds)}${chapterPart}`;
});

async function loadStats() {
  loading.value = true;
  errorText.value = null;
  hoveredIndex.value = null;
  try {
    stats.value = await getReadingStats();
  } catch (err) {
    errorText.value = formatApiError(err, "加载阅读统计失败");
  } finally {
    loading.value = false;
  }
}

function handleKeyDown(event: KeyboardEvent) {
  if (props.open && event.key === "Escape") {
    event.preventDefault();
    emit("close");
  }
}

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      void loadStats();
    } else {
      hoveredIndex.value = null;
    }
  },
);

onMounted(() => {
  window.addEventListener("keydown", handleKeyDown);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleKeyDown);
});
</script>

<template>
  <div v-if="open" class="stats-backdrop" @click.self="emit('close')">
    <section class="stats-card" role="dialog" aria-modal="true" aria-label="阅读统计">
      <header class="stats-header">
        <h2 class="stats-title">阅读统计</h2>
        <button type="button" class="icon-btn" title="关闭 (Esc)" aria-label="关闭" @click="emit('close')">
          <X :size="15" :stroke-width="1.6" />
        </button>
      </header>

      <div v-if="loading && !stats" class="stats-state">正在统计阅读记录…</div>
      <div v-else-if="errorText" class="stats-state is-error">{{ errorText }}</div>
      <div v-else-if="stats" class="stats-body">
        <div class="metric-grid">
          <div class="metric-card">
            <span class="metric-label">今日阅读</span>
            <strong class="metric-value">{{ formatDuration(stats.todaySeconds) }}</strong>
          </div>
          <div class="metric-card">
            <span class="metric-label">连续天数</span>
            <strong class="metric-value">{{ stats.currentStreakDays }} 天</strong>
          </div>
          <div class="metric-card">
            <span class="metric-label">累计阅读</span>
            <strong class="metric-value">{{ formatDuration(stats.totalSeconds) }}</strong>
          </div>
          <div class="metric-card">
            <span class="metric-label">已读完</span>
            <strong class="metric-value">{{ stats.finishedBooksCount }} 本</strong>
          </div>
        </div>

        <section class="chart-section" aria-label="近 14 天阅读时长">
          <div class="chart-head">
            <span class="chart-title">近 14 天</span>
            <span class="chart-detail">{{ focusedSummary }}</span>
          </div>

          <svg
            class="chart-svg"
            :viewBox="`0 0 ${CHART_WIDTH} ${CHART_HEIGHT}`"
            role="img"
            aria-label="近 14 天每日阅读时长柱状图"
            @mouseleave="hoveredIndex = null"
          >
            <line
              :x1="PAD_X"
              :y1="PAD_TOP + PLOT_HEIGHT / 2"
              :x2="CHART_WIDTH - PAD_X"
              :y2="PAD_TOP + PLOT_HEIGHT / 2"
              class="chart-grid-line"
            />
            <line
              :x1="PAD_X"
              :y1="PAD_TOP + PLOT_HEIGHT"
              :x2="CHART_WIDTH - PAD_X"
              :y2="PAD_TOP + PLOT_HEIGHT"
              class="chart-base-line"
            />

            <g
              v-for="bar in bars"
              :key="bar.item.date"
              class="chart-col"
              tabindex="0"
              :aria-label="`${bar.item.date}，${formatDuration(bar.item.durationSeconds)}`"
              @mouseenter="hoveredIndex = bar.idx"
              @focus="hoveredIndex = bar.idx"
              @blur="hoveredIndex = null"
            >
              <rect
                :x="bar.slotX"
                :y="PAD_TOP"
                :width="bar.slotWidth"
                :height="PLOT_HEIGHT"
                fill="transparent"
              />
              <rect
                :x="bar.x"
                :y="bar.y"
                :width="bar.barWidth"
                :height="bar.height"
                rx="2"
                class="chart-bar"
                :class="{
                  'is-empty': !bar.hasData,
                  'is-today': bar.isToday && bar.hasData,
                  'is-hovered': hoveredIndex === bar.idx,
                }"
              />
              <text
                v-if="bar.showLabel"
                :x="bar.centerX"
                :y="CHART_HEIGHT - 8"
                text-anchor="middle"
                class="chart-label"
                :class="{ 'is-hovered': hoveredIndex === bar.idx || bar.isToday }"
              >
                {{ bar.label }}
              </text>
            </g>
          </svg>
        </section>
      </div>
    </section>
  </div>
</template>

<style scoped>
.stats-backdrop {
  position: fixed;
  inset: 0;
  z-index: 60;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: calc(20px + var(--safe-top)) calc(16px + var(--safe-right))
    calc(20px + var(--safe-bottom)) calc(16px + var(--safe-left));
  background-color: var(--backdrop-dim);
}

.stats-card {
  width: 100%;
  max-width: 620px;
  max-height: calc(100dvh - 40px - var(--safe-top) - var(--safe-bottom));
  background-color: var(--bg-elevated);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-md);
  color: var(--text-primary);
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.stats-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  height: 44px;
  padding: 0 10px 0 18px;
  border-bottom: 1px solid var(--border-subtle);
}

.stats-title {
  margin: 0;
  font-size: 14px;
  font-weight: 500;
  color: var(--text-primary);
}

.stats-state {
  padding: 56px 24px;
  text-align: center;
  font-size: 13px;
  color: var(--text-muted);
}

.stats-state.is-error {
  color: var(--danger);
}

.stats-body {
  padding: 18px;
  display: flex;
  flex-direction: column;
  gap: 18px;
  overflow-y: auto;
}

.metric-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 10px;
}

.metric-card {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 12px 14px;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  background-color: var(--bg-page);
}

.metric-label {
  font-size: 11.5px;
  color: var(--text-muted);
}

.metric-value {
  font-size: 16px;
  font-weight: 600;
  line-height: 1.25;
  color: var(--text-primary);
  font-variant-numeric: tabular-nums;
}

.chart-section {
  padding: 14px 14px 10px;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  background-color: var(--bg-page);
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.chart-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.chart-title {
  font-size: 12px;
  color: var(--text-secondary);
}

.chart-detail {
  font-size: 12px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.chart-svg {
  width: 100%;
  height: auto;
  display: block;
}

.chart-grid-line {
  stroke: var(--border-subtle);
  stroke-width: 1;
  stroke-dasharray: 3 3;
}

.chart-base-line {
  stroke: var(--border-subtle);
  stroke-width: 1;
}

.chart-col {
  outline: none;
  cursor: default;
}

.chart-bar {
  fill: var(--border-strong);
  transition: fill var(--transition-fast);
}

.chart-bar.is-empty {
  fill: var(--border-subtle);
}

.chart-bar.is-today,
.chart-bar.is-hovered {
  fill: var(--accent);
}

.chart-bar.is-empty.is-hovered {
  fill: var(--border-strong);
}

.chart-label {
  font-size: 10px;
  fill: var(--text-muted);
  font-variant-numeric: tabular-nums;
  user-select: none;
}

.chart-label.is-hovered {
  fill: var(--text-primary);
}

@media (max-width: 560px) {
  .metric-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
</style>
