<script setup lang="ts">
import { Plus, Trash2 } from "lucide-vue-next";
import DrawerShell from "@/components/layout/DrawerShell.vue";
import type { BookmarkItem } from "@/types";
import { formatPercent } from "@/utils/format";

defineProps<{
  open: boolean;
  bookmarks: BookmarkItem[];
}>();

const emit = defineEmits<{
  close: [];
  add: [];
  jump: [item: BookmarkItem];
  remove: [bookmarkId: number];
}>();
</script>

<template>
  <DrawerShell :open="open" :title="`书签（${bookmarks.length}）`" side="right" :width="320" @close="emit('close')">
    <template #header-extra>
      <button
        type="button"
        class="icon-btn"
        title="在当前位置添加书签 (Ctrl+B)"
        aria-label="添加书签"
        @click="emit('add')"
      >
        <Plus :size="15" :stroke-width="1.6" />
      </button>
    </template>

    <div v-if="bookmarks.length === 0" class="bm-empty">
      <p class="bm-empty-text">暂无书签</p>
      <button type="button" class="btn" @click="emit('add')">收藏当前位置</button>
    </div>

    <div v-else class="bm-list">
      <div
        v-for="item in bookmarks"
        :key="item.id"
        class="bm-item"
        role="button"
        tabindex="0"
        @click="emit('jump', item)"
        @keydown.enter.prevent="emit('jump', item)"
      >
        <div class="bm-head">
          <span class="bm-chapter text-ellipsis">{{ item.chapterTitle }}</span>
          <span class="bm-ratio">{{ formatPercent(item.scrollRatio) }}</span>
          <button
            type="button"
            class="icon-btn bm-del"
            title="删除书签"
            aria-label="删除书签"
            @click.stop="emit('remove', item.id)"
          >
            <Trash2 :size="13" :stroke-width="1.6" />
          </button>
        </div>
        <p class="bm-excerpt">{{ item.excerpt }}</p>
      </div>
    </div>
  </DrawerShell>
</template>

<style scoped>
.bm-empty {
  padding: 48px 16px;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
}

.bm-empty-text {
  margin: 0;
  font-size: 13px;
  color: var(--text-muted);
}

.bm-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
}

.bm-item {
  padding: 11px 10px 11px 14px;
  border-bottom: 1px solid var(--border-subtle);
  cursor: pointer;
}

.bm-item:hover {
  background-color: var(--bg-hover);
}

.bm-head {
  display: flex;
  align-items: center;
  gap: 6px;
}

.bm-chapter {
  flex: 1;
  min-width: 0;
  font-size: 12px;
  color: var(--text-secondary);
}

.bm-ratio {
  font-size: 11px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.bm-del {
  width: 24px;
  height: 24px;
  opacity: 0;
}

.bm-item:hover .bm-del {
  opacity: 1;
}

.bm-excerpt {
  margin: 4px 0 0;
  font-size: 12.5px;
  line-height: 1.5;
  color: var(--text-primary);
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
</style>
