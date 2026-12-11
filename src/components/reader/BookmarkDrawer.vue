<script setup lang="ts">
import { nextTick, ref, watch } from "vue";
import { Pencil, Plus, Trash2 } from "lucide-vue-next";
import DrawerShell from "@/components/layout/DrawerShell.vue";
import type { BookmarkItem } from "@/types";
import { formatPercent } from "@/utils/format";

const props = defineProps<{
  open: boolean;
  bookmarks: BookmarkItem[];
}>();

const emit = defineEmits<{
  close: [];
  add: [];
  jump: [item: BookmarkItem];
  updateNote: [bookmarkId: number, note: string];
  remove: [bookmarkId: number];
}>();

const editingId = ref<number | null>(null);
const noteDraft = ref("");
let textareaEl: HTMLTextAreaElement | null = null;

function setTextareaRef(el: unknown) {
  textareaEl = el instanceof HTMLTextAreaElement ? el : null;
}

async function startEdit(item: BookmarkItem) {
  editingId.value = item.id;
  noteDraft.value = item.note;
  await nextTick();
  textareaEl?.focus();
  textareaEl?.setSelectionRange(noteDraft.value.length, noteDraft.value.length);
}

function cancelEdit() {
  editingId.value = null;
  noteDraft.value = "";
}

function saveEdit(item: BookmarkItem) {
  const next = noteDraft.value.trim();
  editingId.value = null;
  noteDraft.value = "";
  if (next !== item.note) {
    emit("updateNote", item.id, next);
  }
}

watch(
  () => props.open,
  (isOpen) => {
    if (!isOpen) {
      cancelEdit();
    }
  },
);
</script>

<template>
  <DrawerShell :open="open" :title="`书签（${bookmarks.length}）`" side="right" :width="328" @close="emit('close')">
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
        :class="{ 'is-editing': editingId === item.id }"
        role="button"
        tabindex="0"
        @click="editingId === item.id ? undefined : emit('jump', item)"
        @keydown.enter.prevent="editingId === item.id ? undefined : emit('jump', item)"
      >
        <div class="bm-head">
          <span class="bm-chapter text-ellipsis">{{ item.chapterTitle }}</span>
          <span class="bm-ratio">{{ formatPercent(item.scrollRatio) }}</span>
          <button
            type="button"
            class="icon-btn bm-action"
            title="编辑备注"
            aria-label="编辑备注"
            @click.stop="startEdit(item)"
          >
            <Pencil :size="12.5" :stroke-width="1.6" />
          </button>
          <button
            type="button"
            class="icon-btn bm-action"
            title="删除书签"
            aria-label="删除书签"
            @click.stop="emit('remove', item.id)"
          >
            <Trash2 :size="13" :stroke-width="1.6" />
          </button>
        </div>

        <p class="bm-excerpt">{{ item.excerpt }}</p>

        <div v-if="editingId === item.id" class="bm-editor" @click.stop>
          <textarea
            :ref="setTextareaRef"
            v-model="noteDraft"
            class="bm-textarea"
            rows="2"
            maxlength="300"
            placeholder="记录一点批注（Ctrl+Enter 保存，Esc 取消）"
            @keydown.stop
            @keydown.esc.prevent.stop="cancelEdit"
            @keydown.ctrl.enter.prevent.stop="saveEdit(item)"
            @keydown.meta.enter.prevent.stop="saveEdit(item)"
          />
          <div class="bm-editor-actions">
            <span class="bm-char-count">{{ noteDraft.length }}/300</span>
            <button type="button" class="btn bm-btn" @click="cancelEdit">取消</button>
            <button type="button" class="btn btn-primary bm-btn" @click="saveEdit(item)">保存</button>
          </div>
        </div>
        <p v-else-if="item.note" class="bm-note">{{ item.note }}</p>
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

.bm-item.is-editing {
  background-color: var(--bg-surface);
  cursor: default;
}

.bm-head {
  display: flex;
  align-items: center;
  gap: 4px;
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
  margin-right: 2px;
}

.bm-action {
  width: 24px;
  height: 24px;
  opacity: 0;
}

.bm-item:hover .bm-action,
.bm-item:focus-within .bm-action {
  opacity: 1;
}

.bm-excerpt {
  margin: 4px 0 0;
  font-size: 12.5px;
  line-height: 1.5;
  color: var(--text-primary);
  display: -webkit-box;
  line-clamp: 2;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}

.bm-note {
  margin: 6px 0 0;
  padding-left: 8px;
  border-left: 2px solid var(--border-strong);
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-secondary);
  white-space: pre-wrap;
  word-break: break-word;
}

.bm-editor {
  margin-top: 8px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.bm-textarea {
  width: 100%;
  padding: 6px 8px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-strong);
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-size: 12px;
  line-height: 1.5;
  resize: vertical;
  min-height: 54px;
}

.bm-editor-actions {
  display: flex;
  align-items: center;
  gap: 6px;
}

.bm-char-count {
  margin-right: auto;
  font-size: 11px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.bm-btn {
  height: 25px;
  padding: 0 9px;
  font-size: 12px;
}
</style>
