<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { Pencil, Plus, Trash2 } from "lucide-vue-next";
import DrawerShell from "@/components/layout/DrawerShell.vue";
import type { BookHighlight, BookmarkItem, ChapterMeta, HighlightColor } from "@/types";
import { formatPercent } from "@/utils/format";

type DrawerTab = "bookmarks" | "highlights";

const props = defineProps<{
  open: boolean;
  bookmarks: BookmarkItem[];
  highlights: BookHighlight[];
  chapters: ChapterMeta[];
}>();

const emit = defineEmits<{
  close: [];
  add: [];
  jump: [item: BookmarkItem];
  updateNote: [bookmarkId: number, note: string];
  remove: [bookmarkId: number];
  jumpHighlight: [item: BookHighlight];
  updateHighlightNote: [highlightId: string, note: string];
  removeHighlight: [highlightId: string];
}>();

const activeTab = ref<DrawerTab>("bookmarks");
const editingBookmarkId = ref<number | null>(null);
const editingHighlightId = ref<string | null>(null);
const noteDraft = ref("");
let textareaEl: HTMLTextAreaElement | null = null;

const chapterTitleMap = computed(() => {
  const map = new Map<number, string>();
  for (const ch of props.chapters) {
    map.set(ch.chapterIndex, ch.title);
  }
  return map;
});

function chapterTitleOf(chapterIndex: number): string {
  return chapterTitleMap.value.get(chapterIndex) ?? `第 ${chapterIndex + 1} 章`;
}

function colorLineVar(color: HighlightColor): string {
  if (color === "sage") return "var(--hl-sage-line)";
  if (color === "rose") return "var(--hl-rose-line)";
  return "var(--hl-amber-line)";
}

function setTextareaRef(el: unknown) {
  textareaEl = el instanceof HTMLTextAreaElement ? el : null;
}

function cancelEdit() {
  editingBookmarkId.value = null;
  editingHighlightId.value = null;
  noteDraft.value = "";
}

async function startEditBookmark(item: BookmarkItem) {
  editingHighlightId.value = null;
  editingBookmarkId.value = item.id;
  noteDraft.value = item.note;
  await nextTick();
  textareaEl?.focus();
  textareaEl?.setSelectionRange(noteDraft.value.length, noteDraft.value.length);
}

function saveBookmarkEdit(item: BookmarkItem) {
  const next = noteDraft.value.trim();
  cancelEdit();
  if (next !== item.note) {
    emit("updateNote", item.id, next);
  }
}

async function startEditHighlight(item: BookHighlight) {
  editingBookmarkId.value = null;
  editingHighlightId.value = item.id;
  noteDraft.value = item.note;
  await nextTick();
  textareaEl?.focus();
  textareaEl?.setSelectionRange(noteDraft.value.length, noteDraft.value.length);
}

function saveHighlightEdit(item: BookHighlight) {
  const next = noteDraft.value.trim();
  cancelEdit();
  if (next !== item.note) {
    emit("updateHighlightNote", item.id, next);
  }
}

function switchTab(tab: DrawerTab) {
  if (activeTab.value === tab) return;
  cancelEdit();
  activeTab.value = tab;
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
  <DrawerShell :open="open" title="书签与标注" side="right" :width="336" @close="emit('close')">
    <template #header-extra>
      <button
        v-if="activeTab === 'bookmarks'"
        type="button"
        class="icon-btn"
        title="在当前位置添加书签 (Ctrl+B)"
        aria-label="添加书签"
        @click="emit('add')"
      >
        <Plus :size="15" :stroke-width="1.6" />
      </button>
    </template>

    <div class="tab-bar" role="tablist" aria-label="书签与标注切换">
      <div class="seg-group">
        <button
          type="button"
          class="seg-btn"
          :class="{ 'is-active': activeTab === 'bookmarks' }"
          role="tab"
          :aria-selected="activeTab === 'bookmarks'"
          @click="switchTab('bookmarks')"
        >
          书签（{{ bookmarks.length }}）
        </button>
        <button
          type="button"
          class="seg-btn"
          :class="{ 'is-active': activeTab === 'highlights' }"
          role="tab"
          :aria-selected="activeTab === 'highlights'"
          @click="switchTab('highlights')"
        >
          标注（{{ highlights.length }}）
        </button>
      </div>
    </div>

    <!-- 书签列表 -->
    <template v-if="activeTab === 'bookmarks'">
      <div v-if="bookmarks.length === 0" class="bm-empty">
        <p class="bm-empty-text">暂无书签</p>
        <button type="button" class="btn" @click="emit('add')">收藏当前位置</button>
      </div>

      <div v-else class="bm-list">
        <div
          v-for="item in bookmarks"
          :key="item.id"
          class="bm-item"
          :class="{ 'is-editing': editingBookmarkId === item.id }"
          role="button"
          tabindex="0"
          @click="editingBookmarkId === item.id ? undefined : emit('jump', item)"
          @keydown.enter.prevent="editingBookmarkId === item.id ? undefined : emit('jump', item)"
        >
          <div class="bm-head">
            <span class="bm-chapter text-ellipsis">{{ item.chapterTitle }}</span>
            <span class="bm-ratio">{{ formatPercent(item.scrollRatio) }}</span>
            <button
              type="button"
              class="icon-btn bm-action"
              title="编辑备注"
              aria-label="编辑备注"
              @click.stop="startEditBookmark(item)"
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

          <div v-if="editingBookmarkId === item.id" class="bm-editor" @click.stop>
            <textarea
              :ref="setTextareaRef"
              v-model="noteDraft"
              class="bm-textarea"
              rows="2"
              maxlength="300"
              placeholder="记录一点批注（Ctrl+Enter 保存，Esc 取消）"
              @keydown.stop
              @keydown.esc.prevent.stop="cancelEdit"
              @keydown.ctrl.enter.prevent.stop="saveBookmarkEdit(item)"
              @keydown.meta.enter.prevent.stop="saveBookmarkEdit(item)"
            />
            <div class="bm-editor-actions">
              <span class="bm-char-count">{{ noteDraft.length }}/300</span>
              <button type="button" class="btn bm-btn" @click="cancelEdit">取消</button>
              <button type="button" class="btn btn-primary bm-btn" @click="saveBookmarkEdit(item)">
                保存
              </button>
            </div>
          </div>
          <p v-else-if="item.note" class="bm-note">{{ item.note }}</p>
        </div>
      </div>
    </template>

    <!-- 高亮标注列表 -->
    <template v-else>
      <div v-if="highlights.length === 0" class="bm-empty">
        <p class="bm-empty-text">暂无划词标注</p>
        <p class="bm-empty-sub">在正文中选中文字即可高亮并记录批注</p>
      </div>

      <div v-else class="bm-list">
        <div
          v-for="item in highlights"
          :key="item.id"
          class="bm-item"
          :class="{ 'is-editing': editingHighlightId === item.id }"
          role="button"
          tabindex="0"
          @click="editingHighlightId === item.id ? undefined : emit('jumpHighlight', item)"
          @keydown.enter.prevent="editingHighlightId === item.id ? undefined : emit('jumpHighlight', item)"
        >
          <div class="bm-head">
            <span
              class="hl-swatch"
              :style="{ backgroundColor: colorLineVar(item.color) }"
              aria-hidden="true"
            />
            <span class="bm-chapter text-ellipsis">{{ chapterTitleOf(item.chapterIndex) }}</span>
            <button
              type="button"
              class="icon-btn bm-action"
              title="编辑批注"
              aria-label="编辑批注"
              @click.stop="startEditHighlight(item)"
            >
              <Pencil :size="12.5" :stroke-width="1.6" />
            </button>
            <button
              type="button"
              class="icon-btn bm-action"
              title="删除标注"
              aria-label="删除标注"
              @click.stop="emit('removeHighlight', item.id)"
            >
              <Trash2 :size="13" :stroke-width="1.6" />
            </button>
          </div>

          <p class="hl-quote" :style="{ borderLeftColor: colorLineVar(item.color) }">
            {{ item.quoteText }}
          </p>

          <div v-if="editingHighlightId === item.id" class="bm-editor" @click.stop>
            <textarea
              :ref="setTextareaRef"
              v-model="noteDraft"
              class="bm-textarea"
              rows="2"
              maxlength="500"
              placeholder="记录一点批注（Ctrl+Enter 保存，Esc 取消）"
              @keydown.stop
              @keydown.esc.prevent.stop="cancelEdit"
              @keydown.ctrl.enter.prevent.stop="saveHighlightEdit(item)"
              @keydown.meta.enter.prevent.stop="saveHighlightEdit(item)"
            />
            <div class="bm-editor-actions">
              <span class="bm-char-count">{{ noteDraft.length }}/500</span>
              <button type="button" class="btn bm-btn" @click="cancelEdit">取消</button>
              <button type="button" class="btn btn-primary bm-btn" @click="saveHighlightEdit(item)">
                保存
              </button>
            </div>
          </div>
          <p v-else-if="item.note" class="bm-note">{{ item.note }}</p>
        </div>
      </div>
    </template>
  </DrawerShell>
</template>

<style scoped>
.tab-bar {
  padding: 10px 12px;
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.seg-group {
  display: grid;
  grid-template-columns: repeat(2, 1fr);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  overflow: hidden;
}

.seg-btn {
  height: 28px;
  font-size: 12px;
  color: var(--text-secondary);
  background-color: var(--bg-page);
  font-variant-numeric: tabular-nums;
}

.seg-btn + .seg-btn {
  border-left: 1px solid var(--border-subtle);
}

.seg-btn.is-active {
  background-color: var(--bg-active);
  color: var(--text-primary);
  font-weight: 500;
}

.bm-empty {
  padding: 48px 16px;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
}

.bm-empty-text {
  margin: 0;
  font-size: 13px;
  color: var(--text-muted);
}

.bm-empty-sub {
  margin: 0;
  font-size: 12px;
  color: var(--text-muted);
}

.bm-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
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
  gap: 6px;
}

.hl-swatch {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  flex-shrink: 0;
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

.hl-quote {
  margin: 5px 0 0;
  padding-left: 8px;
  border-left: 2px solid var(--hl-amber-line);
  font-size: 12.5px;
  line-height: 1.55;
  color: var(--text-primary);
  display: -webkit-box;
  line-clamp: 3;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
  overflow: hidden;
  word-break: break-word;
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
