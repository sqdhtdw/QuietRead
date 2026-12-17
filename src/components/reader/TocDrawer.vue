<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { Search, X } from "lucide-vue-next";
import DrawerShell from "@/components/layout/DrawerShell.vue";
import { useVirtualList } from "@/composables/useVirtualList";
import type { ChapterMeta } from "@/types";

const ITEM_HEIGHT = 38;

const props = defineProps<{
  open: boolean;
  chapters: ChapterMeta[];
  currentIndex: number;
}>();

const emit = defineEmits<{
  close: [];
  select: [chapterIndex: number];
}>();

const filterText = ref("");
const listRef = ref<HTMLElement | null>(null);

const filtered = computed(() => {
  const kw = filterText.value.trim().toLowerCase();
  if (!kw) return props.chapters;
  return props.chapters.filter((ch) => ch.title.toLowerCase().includes(kw));
});

const { totalHeight, visibleItems, scrollToIndex, syncViewport } = useVirtualList(
  filtered,
  listRef,
  ITEM_HEIGHT,
  12,
);

let openRafId: number | null = null;

function cancelOpenRaf() {
  if (openRafId !== null) {
    window.cancelAnimationFrame(openRafId);
    openRafId = null;
  }
}

watch(
  () => props.open,
  async (isOpen) => {
    cancelOpenRaf();
    if (!isOpen) return;
    await nextTick();
    openRafId = window.requestAnimationFrame(() => {
      openRafId = null;
      if (!props.open) return;
      syncViewport();
      const pos = filtered.value.findIndex((c) => c.chapterIndex === props.currentIndex);
      if (pos >= 0) {
        scrollToIndex(pos);
      } else {
        scrollToIndex(0);
      }
    });
  },
);

watch(filterText, async () => {
  if (!props.open) return;
  await nextTick();
  if (listRef.value) {
    listRef.value.scrollTop = 0;
  }
  syncViewport();
});

onBeforeUnmount(() => {
  cancelOpenRaf();
});
</script>

<template>
  <DrawerShell :open="open" :title="`目录（${chapters.length}）`" side="left" :width="330" @close="emit('close')">
    <div class="toc-filter">
      <Search :size="13" :stroke-width="1.6" class="toc-filter-icon" />
      <input
        v-model="filterText"
        type="text"
        class="toc-filter-input"
        placeholder="筛选章节标题"
        aria-label="筛选章节标题"
      />
      <button
        v-if="filterText"
        type="button"
        class="toc-filter-clear"
        aria-label="清空"
        @click="filterText = ''"
      >
        <X :size="12" :stroke-width="1.7" />
      </button>
    </div>

    <div v-if="filtered.length === 0" class="toc-empty">未找到匹配章节</div>

    <div v-else ref="listRef" class="toc-list">
      <div class="toc-spacer" :style="{ height: `${totalHeight}px` }">
        <button
          v-for="row in visibleItems"
          :key="row.item.chapterIndex"
          type="button"
          class="toc-row text-ellipsis"
          :class="{ 'is-current': row.item.chapterIndex === currentIndex }"
          :style="{
            transform: `translateY(${row.top}px)`,
            height: `${ITEM_HEIGHT}px`,
            paddingLeft: `${16 + Math.min(row.item.level, 4) * 14}px`,
          }"
          :title="row.item.title"
          @click="emit('select', row.item.chapterIndex)"
        >
          {{ row.item.title }}
        </button>
      </div>
    </div>
  </DrawerShell>
</template>

<style scoped>
.toc-filter {
  position: relative;
  display: flex;
  align-items: center;
  padding: 10px 12px;
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.toc-filter-icon {
  position: absolute;
  left: 22px;
  color: var(--text-muted);
  pointer-events: none;
}

.toc-filter-input {
  width: 100%;
  height: 29px;
  padding: 0 26px 0 29px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  font-size: 12.5px;
  color: var(--text-primary);
}

.toc-filter-clear {
  position: absolute;
  right: 18px;
  color: var(--text-muted);
  display: inline-flex;
  align-items: center;
}

.toc-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  position: relative;
}

.toc-spacer {
  position: relative;
  width: 100%;
}

.toc-row {
  position: absolute;
  left: 0;
  right: 0;
  top: 0;
  padding-right: 14px;
  text-align: left;
  font-size: 13px;
  color: var(--text-secondary);
  border-bottom: 1px solid transparent;
}

.toc-row:hover {
  background-color: var(--bg-hover);
  color: var(--text-primary);
}

.toc-row.is-current {
  background-color: var(--bg-active);
  color: var(--text-primary);
  font-weight: 500;
}

.toc-empty {
  padding: 36px 16px;
  text-align: center;
  font-size: 13px;
  color: var(--text-muted);
}
</style>
