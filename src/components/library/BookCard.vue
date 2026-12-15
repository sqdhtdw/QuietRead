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
    <div class="cover-frame" :style="hasCover ? undefined : { backgroundColor: toneVar }">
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
          <span class="paper-spine-rule" aria-hidden="true" />
          <div class="paper-cover-body">
            <span class="paper-title">{{ book.title }}</span>
            <span v-if="book.author" class="paper-author text-ellipsis">{{ book.author }}</span>
          </div>
          <span class="paper-format">{{ formatLabel }}</span>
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
          <span>{{ progressText }}</span>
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

    <div class="list-thumb" :style="hasCover ? undefined : { backgroundColor: toneVar }">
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
  gap: 10px;
  cursor: pointer;
  min-width: 0;
}

.cover-frame {
  position: relative;
  width: 100%;
  aspect-ratio: 3 / 4;
  flex-shrink: 0;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  overflow: hidden;
  transition: border-color var(--transition-fast), box-shadow var(--transition-fast);
}

.card-grid:hover .cover-frame {
  border-color: var(--border-strong);
  box-shadow: var(--shadow-subtle);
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
  padding: 12px;
  display: flex;
}

.paper-cover-inner {
  position: relative;
  flex: 1;
  border: 1px solid var(--cover-rule);
  padding: 16px 12px 10px 16px;
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  min-width: 0;
}

.paper-spine-rule {
  position: absolute;
  left: 6px;
  top: 0;
  bottom: 0;
  width: 1px;
  background-color: var(--cover-rule);
}

.paper-cover-body {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
}

.paper-title {
  font-family: var(--font-reader-default);
  font-size: 15px;
  font-weight: 500;
  line-height: 1.48;
  letter-spacing: 0.04em;
  color: var(--cover-ink);
  display: -webkit-box;
  -webkit-line-clamp: 4;
  -webkit-box-orient: vertical;
  overflow: hidden;
  word-break: break-word;
}

.paper-author {
  font-size: 11.5px;
  color: var(--cover-ink-muted);
}

.paper-format {
  align-self: flex-end;
  font-size: 10px;
  letter-spacing: 0.08em;
  color: var(--cover-ink-muted);
}

.format-badge {
  position: absolute;
  left: 8px;
  bottom: 8px;
  padding: 1px 5px;
  border-radius: 2px;
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-elevated);
  color: var(--text-secondary);
  font-size: 10px;
  letter-spacing: 0.06em;
  line-height: 1.4;
}

.pin-badge {
  position: absolute;
  left: 7px;
  top: 7px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 20px;
  height: 20px;
  border-radius: 3px;
  background-color: var(--bg-elevated);
  border: 1px solid var(--border-subtle);
  color: var(--accent);
}

.more-trigger {
  position: absolute;
  right: 7px;
  top: 7px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  border-radius: 3px;
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-elevated);
  color: var(--text-secondary);
  opacity: 0;
  transition: opacity var(--transition-fast), color var(--transition-fast);
}

.card-grid:hover .more-trigger,
.card-grid:focus-within .more-trigger {
  opacity: 1;
}

.more-trigger:hover {
  color: var(--text-primary);
}

.card-meta {
  display: flex;
  flex-direction: column;
  flex: 1;
  gap: 6px;
  min-width: 0;
}

.card-title {
  margin: 0;
  font-size: 13.5px;
  font-weight: 500;
  line-height: 1.4;
  height: 2.8em;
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
  font-size: 12px;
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
  height: 2px;
  background-color: var(--border-subtle);
  overflow: hidden;
}

.progress-fill {
  height: 100%;
  background-color: var(--accent);
}

/* 列表模式 */
.card-list {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 11px 12px;
  border-bottom: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  cursor: pointer;
  transition: background-color var(--transition-fast);
}

.card-list:hover {
  background-color: var(--bg-hover);
}

.list-thumb {
  width: 34px;
  height: 46px;
  border-radius: 3px;
  border: 1px solid var(--border-subtle);
  overflow: hidden;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
}

.list-thumb-char {
  font-family: var(--font-reader-default);
  font-size: 15px;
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
  color: var(--accent);
}

.list-title {
  margin: 0;
  font-size: 14px;
  font-weight: 500;
  color: var(--text-primary);
}

.list-format {
  flex-shrink: 0;
  padding: 0 5px;
  border-radius: 2px;
  border: 1px solid var(--border-subtle);
  font-size: 10px;
  letter-spacing: 0.06em;
  color: var(--text-muted);
  line-height: 1.5;
}

.list-sub {
  font-size: 12px;
  color: var(--text-secondary);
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
  box-shadow: 0 0 0 1px var(--accent);
}

.select-box {
  position: absolute;
  left: 8px;
  top: 8px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 18px;
  height: 18px;
  border-radius: 3px;
  border: 1.5px solid var(--border-strong);
  background-color: var(--bg-elevated);
  color: var(--accent-contrast);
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
  background-color: var(--bg-active);
}

.list-group-tag {
  flex-shrink: 0;
  max-width: 110px;
  padding: 0 6px;
  border-radius: 2px;
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-surface);
  font-size: 10.5px;
  color: var(--text-secondary);
  line-height: 1.55;
}

.card-list:hover .list-more {
  opacity: 1;
}
</style>
