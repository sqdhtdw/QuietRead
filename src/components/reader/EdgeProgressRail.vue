<script setup lang="ts">
import { computed, ref } from "vue";
import type { BookHighlight, BookmarkItem, ChapterMeta, HighlightColor } from "@/types";

interface RailTick {
  key: string;
  kind: "bookmark" | "highlight";
  color?: HighlightColor;
  chapterIndex: number;
  chapterTitle: string;
  summary: string;
  percent: number;
  bookmark?: BookmarkItem;
  highlight?: BookHighlight;
}

const props = defineProps<{
  bookmarks: BookmarkItem[];
  highlights: BookHighlight[];
  chapters: ChapterMeta[];
  totalChapters: number;
  visible: boolean;
}>();

const emit = defineEmits<{
  jumpBookmark: [item: BookmarkItem];
  jumpHighlight: [item: BookHighlight];
}>();

const hoveredKey = ref<string | null>(null);

const chapterTitleMap = computed(() => {
  const map = new Map<number, string>();
  for (const ch of props.chapters) {
    map.set(ch.chapterIndex, ch.title);
  }
  return map;
});

function resolveChapterTitle(index: number, fallback?: string): string {
  const fromMap = chapterTitleMap.value.get(index)?.trim();
  if (fromMap) return fromMap;
  if (fallback?.trim()) return fallback.trim();
  return `第 ${index + 1} 章`;
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

function truncateText(raw: string, limit: number): string {
  const normalized = raw.replace(/\s+/g, " ").trim();
  const chars = Array.from(normalized);
  if (chars.length <= limit) return normalized;
  return `${chars.slice(0, limit).join("")}…`;
}

const ticks = computed<RailTick[]>(() => {
  if (!props.visible) return [];
  const denom = Math.max(props.totalChapters, props.chapters.length, 1);
  const items: RailTick[] = [];

  for (const bm of props.bookmarks) {
    const chapterProgress = Number.isFinite(bm.scrollRatio) ? clamp(bm.scrollRatio, 0, 1) : 0;
    const percent = clamp((bm.chapterIndex + chapterProgress) / denom, 0, 1) * 100;
    const note = bm.note.trim();
    const excerpt = bm.excerpt.trim();
    const summary = note
      ? excerpt
        ? `${truncateText(note, 36)} · ${truncateText(excerpt, 36)}`
        : truncateText(note, 68)
      : excerpt
        ? truncateText(excerpt, 68)
        : "书签位置";
    items.push({
      key: `bm-${bm.id}`,
      kind: "bookmark",
      chapterIndex: bm.chapterIndex,
      chapterTitle: resolveChapterTitle(bm.chapterIndex, bm.chapterTitle),
      summary,
      percent,
      bookmark: bm,
    });
  }

  // 同章节多条划线按出现次序在章节跨度内均匀分布，避免坐标重叠
  const chapterHlGroups = new Map<number, BookHighlight[]>();
  for (const hl of props.highlights) {
    const group = chapterHlGroups.get(hl.chapterIndex);
    if (group) {
      group.push(hl);
    } else {
      chapterHlGroups.set(hl.chapterIndex, [hl]);
    }
  }

  for (const [chIdx, group] of chapterHlGroups.entries()) {
    const count = group.length;
    group.forEach((hl, idx) => {
      const chapterProgress = count > 1 ? (idx + 0.5) / count : 0.5;
      const percent = clamp((chIdx + chapterProgress) / denom, 0, 1) * 100;
      const note = hl.note.trim();
      const quote = hl.quoteText.trim();
      const summary = note
        ? `${truncateText(quote, 44)} · 批注：${truncateText(note, 30)}`
        : truncateText(quote, 68);
      items.push({
        key: `hl-${hl.id}`,
        kind: "highlight",
        color: hl.color,
        chapterIndex: hl.chapterIndex,
        chapterTitle: resolveChapterTitle(hl.chapterIndex),
        summary,
        percent,
        highlight: hl,
      });
    });
  }

  items.sort((a, b) => a.percent - b.percent);
  return items;
});

const hoveredTick = computed<RailTick | null>(() => {
  if (!hoveredKey.value) return null;
  return ticks.value.find((t) => t.key === hoveredKey.value) ?? null;
});

const tooltipTopPercent = computed(() => {
  if (!hoveredTick.value) return 50;
  return clamp(hoveredTick.value.percent, 8, 92);
});

function handleClickTick(tick: RailTick) {
  hoveredKey.value = null;
  if (tick.kind === "bookmark" && tick.bookmark) {
    emit("jumpBookmark", tick.bookmark);
  } else if (tick.kind === "highlight" && tick.highlight) {
    emit("jumpHighlight", tick.highlight);
  }
}
</script>

<template>
  <aside
    v-if="visible && ticks.length > 0"
    class="edge-rail"
    data-reader-overlay="edge-rail"
    aria-label="书签与划线进度刻度"
    @mouseleave="hoveredKey = null"
  >
    <div class="rail-track" aria-hidden="true" />

    <button
      v-for="tick in ticks"
      :key="tick.key"
      type="button"
      class="rail-tick"
      :class="[
        tick.kind === 'bookmark' ? 'is-bookmark' : `is-hl-${tick.color ?? 'amber'}`,
        { 'is-hovered': hoveredKey === tick.key },
      ]"
      :style="{ top: `${clamp(tick.percent, 1.5, 98.5)}%` }"
      :aria-label="`${tick.kind === 'bookmark' ? '书签' : '划线'}：${tick.chapterTitle}，${tick.summary}`"
      @mouseenter="hoveredKey = tick.key"
      @focus="hoveredKey = tick.key"
      @blur="hoveredKey = null"
      @click.stop="handleClickTick(tick)"
    >
      <span class="tick-bar" aria-hidden="true" />
    </button>

    <div
      v-if="hoveredTick"
      class="rail-tooltip"
      :style="{ top: `${tooltipTopPercent}%` }"
      role="tooltip"
    >
      <div class="tooltip-head">
        <span
          class="tooltip-badge"
          :class="
            hoveredTick.kind === 'bookmark'
              ? 'is-bookmark'
              : `is-hl-${hoveredTick.color ?? 'amber'}`
          "
        >
          {{ hoveredTick.kind === "bookmark" ? "书签" : "划线" }}
        </span>
        <span class="tooltip-chapter text-ellipsis">{{ hoveredTick.chapterTitle }}</span>
      </div>
      <p class="tooltip-summary">{{ hoveredTick.summary }}</p>
    </div>
  </aside>
</template>

<style scoped>
.edge-rail {
  position: absolute;
  top: calc(var(--titlebar-height) + var(--safe-top) + 12px);
  bottom: calc(42px + var(--safe-bottom));
  right: calc(6px + var(--safe-right));
  width: 10px;
  z-index: var(--z-sticky);
  user-select: none;
}

.rail-track {
  position: absolute;
  top: 0;
  bottom: 0;
  left: 50%;
  width: 1px;
  transform: translateX(-50%);
  background-color: var(--border-subtle);
  pointer-events: none;
}

.rail-tick {
  position: absolute;
  left: 0;
  width: 10px;
  height: 10px;
  padding: 0;
  transform: translateY(-50%);
  display: flex;
  align-items: center;
  justify-content: center;
  background: transparent;
  cursor: pointer;
}

.tick-bar {
  display: block;
  width: 6px;
  height: 2px;
  border-radius: var(--radius-pill);
  transition: width 130ms ease, opacity 130ms ease;
}

.rail-tick.is-hovered .tick-bar,
.rail-tick:focus-visible .tick-bar {
  width: 9px;
  height: 2.5px;
}

.rail-tick.is-bookmark .tick-bar {
  background-color: var(--accent);
}

.rail-tick.is-hl-amber .tick-bar {
  background-color: var(--hl-amber-line);
}

.rail-tick.is-hl-sage .tick-bar {
  background-color: var(--hl-sage-line);
}

.rail-tick.is-hl-rose .tick-bar {
  background-color: var(--hl-rose-line);
}

.rail-tooltip {
  position: absolute;
  right: 18px;
  width: 236px;
  padding: 10px 12px;
  transform: translateY(-50%);
  border: 1px solid var(--glass-border);
  border-radius: var(--radius-md);
  background-color: var(--glass-bg-reader);
  backdrop-filter: var(--glass-filter);
  -webkit-backdrop-filter: var(--glass-filter);
  box-shadow: var(--shadow-float), var(--glass-inner-border);
  overflow: hidden;
  pointer-events: none;
}

.tooltip-head {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-bottom: 5px;
}

.tooltip-badge {
  flex-shrink: 0;
  padding: 1px 7px;
  border-radius: var(--radius-pill);
  font-size: 10.5px;
  font-weight: 500;
  line-height: 1.4;
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-surface);
  color: var(--text-primary);
}

.tooltip-badge.is-bookmark {
  border-color: var(--accent);
  color: var(--accent);
  background-color: var(--accent-soft);
}

.tooltip-badge.is-hl-amber {
  border-color: var(--hl-amber-line);
  background-color: var(--hl-amber);
}

.tooltip-badge.is-hl-sage {
  border-color: var(--hl-sage-line);
  background-color: var(--hl-sage);
}

.tooltip-badge.is-hl-rose {
  border-color: var(--hl-rose-line);
  background-color: var(--hl-rose);
}

.tooltip-chapter {
  flex: 1;
  min-width: 0;
  font-size: 12px;
  font-weight: 600;
  color: var(--text-primary);
}

.tooltip-summary {
  margin: 0;
  font-size: 11.5px;
  line-height: 1.5;
  color: var(--text-secondary);
  display: -webkit-box;
  line-clamp: 2;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  word-break: break-word;
}
</style>
