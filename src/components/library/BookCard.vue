<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { Check, MoreHorizontal, Pin } from "lucide-vue-next";
import type { BookSummary, LibraryViewMode } from "@/types";
import { coverToneIndex, formatPercent, formatRelativeTime } from "@/utils/format";

const props = withDefaults(
  defineProps<{
    book: BookSummary;
    viewMode: LibraryViewMode;
    tagNames: string[];
    batchMode?: boolean;
    selected?: boolean;
  }>(),
  {
    batchMode: false,
    selected: false,
  },
);

const emit = defineEmits<{
  open: [book: BookSummary];
  menu: [book: BookSummary, event: MouseEvent];
  toggleSelect: [book: BookSummary, shiftKey: boolean];
}>();

const imageFailed = ref(false);

watch(
  () => props.book.coverUrl,
  () => {
    imageFailed.value = false;
  },
);

const hasCover = computed(() => Boolean(props.book.coverUrl) && !imageFailed.value);
const toneVar = computed(() => `var(--cover-bg-${coverToneIndex(props.book.title)})`);
const progressText = computed(() => formatPercent(props.book.readPercent));
const progressWidth = computed(() => `${Math.round(Math.min(1, Math.max(0, props.book.readPercent)) * 100)}%`);
const lastReadText = computed(() => formatRelativeTime(props.book.lastReadAt));
const formatLabel = computed(() => props.book.format.toUpperCase());

function handleCardClick(event: MouseEvent) {
  if (props.batchMode) {
    event.preventDefault();
    emit("toggleSelect", props.book, event.shiftKey);
    return;
  }
  emit("open", props.book);
}

function handleCardKeyDown(event: KeyboardEvent) {
  if (props.batchMode) {
    emit("toggleSelect", props.book, event.shiftKey);
    return;
  }
  emit("open", props.book);
}

function handleContextMenu(event: MouseEvent) {
  if (props.batchMode) {
    emit("toggleSelect", props.book, event.shiftKey);
    return;
  }
  emit("menu", props.book, event);
}

function handleMenuClick(event: MouseEvent) {
  event.stopPropagation();
  emit("menu", props.book, event);
}
</script>

<template>
  <!-- 网格纸卷封面卡片 -->
  <article
    v-if="viewMode === 'grid'"
    class="card-grid"
    :class="{ 'is-batch': batchMode, 'is-selected': batchMode && selected }"
    role="button"
    tabindex="0"
    :aria-pressed="batchMode ? selected : undefined"
    @click="handleCardClick"
    @keydown.enter.prevent="handleCardKeyDown"
    @contextmenu.prevent="handleContextMenu"
  >
    <div class="cover-frame" :style="hasCover ? undefined : { background: toneVar }">
      <img
        v-if="hasCover"
        class="cover-img"
        :src="book.coverUrl!"
        :alt="book.title"
        loading="lazy"
        decoding="async"
        @error="imageFailed = true"
      />
      <div v-else class="paper-cover">
        <div class="paper-cover-inner">
          <span class="paper-top-rule" aria-hidden="true" />
          <div class="paper-cover-body">
            <span class="paper-title">{{ book.title }}</span>
            <span v-if="book.author" class="paper-author text-ellipsis">{{ book.author }}</span>
          </div>
          <div class="paper-cover-footer">
            <span class="paper-bottom-rule" aria-hidden="true" />
            <span class="paper-format">{{ formatLabel }}</span>
          </div>
        </div>
      </div>

      <span v-if="hasCover" class="format-badge">{{ formatLabel }}</span>
      <span
        v-if="batchMode"
        class="select-box"
        :class="{ 'is-checked': selected }"
        aria-hidden="true"
      >
        <Check v-if="selected" :size="12" :stroke-width="2.4" />
      </span>
      <template v-else>
        <span v-if="book.isPinned" class="pin-badge" title="已置顶" aria-label="已置顶">
          <Pin :size="11" :stroke-width="1.8" />
        </span>
        <button
          type="button"
          class="more-trigger"
          title="更多操作"
          aria-label="更多操作"
          @click="handleMenuClick"
        >
          <MoreHorizontal :size="14" :stroke-width="1.8" />
        </button>
      </template>
    </div>

    <div class="card-meta">
      <h3 class="card-title" :title="book.title">{{ book.title }}</h3>
      <div class="card-bottom">
        <div class="card-sub text-ellipsis">
          <span v-if="book.author">{{ book.author }}</span>
          <span v-if="book.author" class="meta-dot">·</span>
          <span class="tabular-nums">{{ progressText }}</span>
        </div>
        <div class="card-foot text-ellipsis">{{ lastReadText }}</div>
        <div class="progress-track" aria-hidden="true">
          <div class="progress-fill" :style="{ width: progressWidth }" />
        </div>
      </div>
    </div>
  </article>

  <!-- 列表极简书目行 -->
  <article
    v-else
    class="card-list"
    :class="{ 'is-batch': batchMode, 'is-selected': batchMode && selected }"
    role="button"
    tabindex="0"
    :aria-pressed="batchMode ? selected : undefined"
    @click="handleCardClick"
    @keydown.enter.prevent="handleCardKeyDown"
    @contextmenu.prevent="handleContextMenu"
  >
    <span
      v-if="batchMode"
      class="select-box list-select-box"
      :class="{ 'is-checked': selected }"
      aria-hidden="true"
    >
      <Check v-if="selected" :size="12" :stroke-width="2.4" />
    </span>

    <div class="list-thumb" :style="hasCover ? undefined : { background: toneVar }">
      <img
        v-if="hasCover"
        class="cover-img"
        :src="book.coverUrl!"
        :alt="book.title"
        loading="lazy"
        decoding="async"
        @error="imageFailed = true"
      />
      <span v-else class="list-thumb-char">{{ book.title.slice(0, 1) }}</span>
    </div>

    <div class="list-main">
      <div class="list-title-row">
        <Pin v-if="book.isPinned" :size="12" :stroke-width="1.7" class="list-pin" />
        <h3 class="list-title text-ellipsis" :title="book.title">{{ book.title }}</h3>
        <span class="list-format">{{ formatLabel }}</span>
        <span v-if="book.groupName" class="list-group-tag text-ellipsis">{{ book.groupName }}</span>
      </div>
      <div class="list-sub text-ellipsis">
        <span>{{ book.author || "佚名" }}</span>
        <span class="meta-dot">·</span>
        <span>共 {{ book.totalChapters }} 章</span>
        <template v-if="tagNames.length > 0">
          <span class="meta-dot">·</span>
          <span>{{ tagNames.join(" / ") }}</span>
        </template>
      </div>
    </div>

    <div class="list-progress">
      <span class="list-percent">{{ progressText }}</span>
      <div class="progress-track list-track" aria-hidden="true">
        <div class="progress-fill" :style="{ width: progressWidth }" />
      </div>
    </div>

    <span class="list-time">{{ lastReadText }}</span>

    <button
      v-if="!batchMode"
      type="button"
      class="icon-btn list-more"
      title="更多操作"
      aria-label="更多操作"
      @click="handleMenuClick"
    >
      <MoreHorizontal :size="15" :stroke-width="1.7" />
    </button>
  </article>
</template>

<style scoped>
.card-grid {
  display: flex;
  flex-direction: column;
  height: 100%;
  gap: 11px;
  cursor: pointer;
  min-width: 0;
}

.cover-frame {
  position: relative;
  width: 100%;
  aspect-ratio: 3 / 4;
  flex-shrink: 0;
  border-radius: var(--radius-cover);
  border: 1px solid rgba(0, 0, 0, 0.08);
  box-shadow: var(--shadow-cover);
  overflow: hidden;
  transition:
    transform var(--transition-spring),
    box-shadow var(--transition-spring),
    border-color var(--transition-fast);
  will-change: transform;
}

/* Apple Books 实体精装书脊折痕遮罩 */
.cover-frame::before {
  content: "";
  position: absolute;
  inset: 0;
  background: var(--cover-spine-shadow);
  pointer-events: none;
  z-index: 2;
}

/* 封面纸张微光泽与内高光边 */
.cover-frame::after {
  content: "";
  position: absolute;
  inset: 0;
  background: var(--cover-paper-sheen);
  box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.18);
  border-radius: inherit;
  pointer-events: none;
  z-index: 3;
}

.card-grid:hover .cover-frame {
  transform: translateY(-3px) scale(1.015);
  box-shadow: var(--shadow-cover-hover);
}

.cover-img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.paper-cover {
  width: 100%;
  height: 100%;
  padding: 16px 14px 12px 20px;
  display: flex;
}

.paper-cover-inner {
  position: relative;
  flex: 1;
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  min-width: 0;
}

.paper-top-rule {
  display: block;
  width: 24px;
  height: 1.5px;
  border-radius: 1px;
  background-color: var(--cover-rule);
  margin-bottom: 10px;
}

.paper-cover-body {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
  margin-bottom: auto;
}

.paper-title {
  font-family: var(--font-reader-default);
  font-size: 15.5px;
  font-weight: 600;
  line-height: 1.45;
  letter-spacing: 0.03em;
  color: var(--cover-ink);
  display: -webkit-box;
  line-clamp: 4;
  -webkit-line-clamp: 4;
  -webkit-box-orient: vertical;
  overflow: hidden;
  word-break: break-word;
}

.paper-author {
  font-size: 11.5px;
  color: var(--cover-ink-muted);
}

.paper-cover-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-top: 8px;
}

.paper-bottom-rule {
  flex: 1;
  height: 1px;
  background-color: var(--cover-rule);
}

.paper-format {
  font-size: 9.5px;
  font-weight: 600;
  letter-spacing: 0.1em;
  color: var(--cover-ink-muted);
}

.format-badge {
  position: absolute;
  left: 10px;
  bottom: 8px;
  z-index: 4;
  padding: 2px 6px;
  border-radius: var(--radius-pill);
  border: 1px solid var(--glass-border);
  background-color: var(--glass-bg-elevated);
  backdrop-filter: var(--glass-filter-soft);
  -webkit-backdrop-filter: var(--glass-filter-soft);
  color: var(--text-primary);
  font-size: 9.5px;
  font-weight: 600;
  letter-spacing: 0.06em;
  line-height: 1.3;
}

.pin-badge {
  position: absolute;
  left: 9px;
  top: 8px;
  z-index: 4;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  border-radius: var(--radius-pill);
  background-color: var(--glass-bg-elevated);
  backdrop-filter: var(--glass-filter-soft);
  -webkit-backdrop-filter: var(--glass-filter-soft);
  border: 1px solid var(--glass-border);
  box-shadow: var(--shadow-subtle);
  color: var(--accent-warm);
}

.more-trigger {
  position: absolute;
  right: 8px;
  top: 8px;
  z-index: 4;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 26px;
  height: 26px;
  border-radius: var(--radius-pill);
  border: 1px solid var(--glass-border);
  background-color: var(--glass-bg-elevated);
  backdrop-filter: var(--glass-filter-soft);
  -webkit-backdrop-filter: var(--glass-filter-soft);
  box-shadow: var(--shadow-subtle);
  color: var(--text-primary);
  opacity: 0;
  transition: opacity var(--transition-fast), transform var(--transition-fast);
}

.card-grid:hover .more-trigger,
.card-grid:focus-within .more-trigger {
  opacity: 1;
}

.more-trigger:hover {
  transform: scale(1.06);
}

.card-meta {
  display: flex;
  flex-direction: column;
  flex: 1;
  gap: 5px;
  min-width: 0;
  padding: 0 2px;
}

.card-title {
  margin: 0;
  font-size: 13.5px;
  font-weight: 600;
  line-height: 1.38;
  height: 2.76em;
  color: var(--text-primary);
  display: -webkit-box;
  line-clamp: 2;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  word-break: break-word;
}

.card-bottom {
  margin-top: auto;
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}

.card-sub {
  font-size: 11.5px;
  color: var(--text-secondary);
}

.card-foot {
  font-size: 11px;
  color: var(--text-muted);
}

.meta-dot {
  margin: 0 5px;
  color: var(--text-muted);
}

.progress-track {
  margin-top: 4px;
  width: 100%;
  height: 3px;
  border-radius: var(--radius-pill);
  background-color: var(--bg-surface);
  overflow: hidden;
}

.progress-fill {
  height: 100%;
  border-radius: var(--radius-pill);
  background-color: var(--accent);
}

/* 列表模式 */
.card-list {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 10px 14px;
  border-radius: var(--radius-md);
  border: 1px solid transparent;
  background-color: var(--bg-elevated);
  box-shadow: var(--shadow-subtle);
  cursor: pointer;
  transition:
    background-color var(--transition-fast),
    border-color var(--transition-fast),
    transform var(--transition-fast);
}

.card-list:hover {
  border-color: var(--border-subtle);
  background-color: var(--bg-elevated);
  transform: translateY(-1px);
  box-shadow: var(--shadow-card);
}

.list-thumb {
  position: relative;
  width: 36px;
  height: 48px;
  border-radius: var(--radius-xs);
  border: 1px solid rgba(0, 0, 0, 0.08);
  box-shadow: 0 3px 8px rgba(0, 0, 0, 0.12);
  overflow: hidden;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
}

.list-thumb::before {
  content: "";
  position: absolute;
  inset: 0;
  background: var(--cover-spine-shadow);
  pointer-events: none;
}

.list-thumb-char {
  font-family: var(--font-reader-default);
  font-size: 15px;
  font-weight: 600;
  color: var(--cover-ink);
}

.list-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.list-title-row {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.list-pin {
  flex-shrink: 0;
  color: var(--accent-warm);
}

.list-title {
  margin: 0;
  font-size: 14px;
  font-weight: 600;
  color: var(--text-primary);
}

.list-format {
  flex-shrink: 0;
  padding: 1px 6px;
  border-radius: var(--radius-pill);
  background-color: var(--bg-surface);
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 0.05em;
  color: var(--text-secondary);
  line-height: 1.4;
}

.list-sub {
  font-size: 12px;
  color: var(--text-secondary);
  font-variant-numeric: tabular-nums;
}

.list-progress {
  width: 104px;
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 4px;
}

.list-percent {
  font-size: 12px;
  font-weight: 500;
  color: var(--text-secondary);
  font-variant-numeric: tabular-nums;
}

.list-track {
  margin-top: 0;
}

.list-time {
  width: 78px;
  flex-shrink: 0;
  text-align: right;
  font-size: 12px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.list-more {
  flex-shrink: 0;
  opacity: 0.55;
}

.card-grid.is-batch {
  user-select: none;
}

.card-grid.is-selected .cover-frame {
  border-color: var(--accent);
  box-shadow: 0 0 0 2.5px var(--accent), var(--shadow-cover);
}

.select-box {
  position: absolute;
  left: 9px;
  top: 9px;
  z-index: 4;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 20px;
  height: 20px;
  border-radius: var(--radius-pill);
  border: 1.5px solid var(--border-strong);
  background-color: var(--glass-bg-elevated);
  color: var(--accent-contrast);
  box-shadow: var(--shadow-subtle);
  transition: background-color var(--transition-fast), border-color var(--transition-fast);
}

.select-box.is-checked {
  border-color: var(--accent);
  background-color: var(--accent);
}

.list-select-box {
  position: static;
  flex-shrink: 0;
}

.card-list.is-batch {
  user-select: none;
}

.card-list.is-selected {
  border-color: var(--accent);
  background-color: var(--accent-soft);
}

.list-group-tag {
  flex-shrink: 0;
  max-width: 110px;
  padding: 1px 7px;
  border-radius: var(--radius-pill);
  background-color: var(--accent-soft);
  font-size: 10.5px;
  color: var(--accent);
  line-height: 1.5;
}

.card-list:hover .list-more {
  opacity: 1;
}

@media (hover: none) {
  .more-trigger {
    opacity: 0.88;
  }

  .list-more {
    opacity: 0.88;
  }
}

@media (max-width: 639px) {
  .card-list {
    gap: 10px;
    padding: 10px 10px;
  }

  .list-progress {
    width: 64px;
  }

  .list-time {
    display: none;
  }
}
</style>
