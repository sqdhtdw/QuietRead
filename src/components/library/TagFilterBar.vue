<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { CheckSquare, LayoutGrid, List, Pencil, Plus, Trash2 } from "lucide-vue-next";
import type {
  BookSortBy,
  BookStatusCounts,
  BookStatusFilter,
  LibraryViewMode,
  TagItem,
} from "@/types";

const props = defineProps<{
  status: BookStatusFilter;
  statusCounts: BookStatusCounts;
  tagId: number | null;
  tags: TagItem[];
  sortBy: BookSortBy;
  viewMode: LibraryViewMode;
  batchMode: boolean;
}>();

const emit = defineEmits<{
  "update:status": [value: BookStatusFilter];
  "update:tagId": [value: number | null];
  "update:sortBy": [value: BookSortBy];
  "update:viewMode": [value: LibraryViewMode];
  toggleBatch: [];
  createTag: [name: string];
  renameTag: [tag: TagItem, name: string];
  deleteTag: [tag: TagItem];
}>();

const STATUS_OPTIONS: { value: BookStatusFilter; label: string }[] = [
  { value: "all", label: "全部" },
  { value: "reading", label: "在读" },
  { value: "unread", label: "未读" },
  { value: "finished", label: "已读完" },
];

function countForStatus(value: BookStatusFilter): number {
  switch (value) {
    case "reading":
      return props.statusCounts.reading;
    case "unread":
      return props.statusCounts.unread;
    case "finished":
      return props.statusCounts.finished;
    default:
      return props.statusCounts.all;
  }
}

const creating = ref(false);
const newTagName = ref("");
const createInputRef = ref<HTMLInputElement | null>(null);

const editingTagId = ref<number | null>(null);
const editingName = ref("");
let editInputEl: HTMLInputElement | null = null;

function setEditInputRef(el: unknown) {
  editInputEl = el instanceof HTMLInputElement ? el : null;
}

const tagMenu = ref<{ tag: TagItem; x: number; y: number } | null>(null);

async function startCreate() {
  creating.value = true;
  newTagName.value = "";
  await nextTick();
  createInputRef.value?.focus();
}

function submitCreate() {
  const name = newTagName.value.trim();
  creating.value = false;
  newTagName.value = "";
  if (name) {
    emit("createTag", name);
  }
}

function openTagMenu(tag: TagItem, event: MouseEvent) {
  event.preventDefault();
  event.stopPropagation();
  const x = Math.min(event.clientX, window.innerWidth - 136);
  const y = Math.min(event.clientY, window.innerHeight - 92);
  tagMenu.value = { tag, x, y };
}

function closeTagMenu() {
  tagMenu.value = null;
}

async function startRename(tag: TagItem) {
  closeTagMenu();
  editingTagId.value = tag.id;
  editingName.value = tag.name;
  await nextTick();
  editInputEl?.focus();
  editInputEl?.select();
}

function submitRename(tag: TagItem) {
  const name = editingName.value.trim();
  editingTagId.value = null;
  if (name && name !== tag.name) {
    emit("renameTag", tag, name);
  }
}

function handleDeleteTag(tag: TagItem) {
  closeTagMenu();
  emit("deleteTag", tag);
}

function selectStatus(value: BookStatusFilter) {
  emit("update:status", value);
}

function selectTag(id: number) {
  emit("update:tagId", props.tagId === id ? null : id);
}

onMounted(() => {
  window.addEventListener("click", closeTagMenu);
});

onBeforeUnmount(() => {
  window.removeEventListener("click", closeTagMenu);
});
</script>

<template>
  <div class="filter-bar">
    <div class="filter-scroll">
      <div class="segmented-control" role="tablist" aria-label="阅读状态筛选">
        <button
          v-for="opt in STATUS_OPTIONS"
          :key="opt.value"
          type="button"
          role="tab"
          class="segmented-item"
          :class="{ 'is-active': status === opt.value }"
          :aria-selected="status === opt.value"
          @click="selectStatus(opt.value)"
        >
          <span>{{ opt.label }}</span>
          <span class="chip-count">{{ countForStatus(opt.value) }}</span>
        </button>
      </div>

      <span class="filter-divider" aria-hidden="true" />

      <div class="filter-group">
        <template v-for="tag in tags" :key="tag.id">
          <input
            v-if="editingTagId === tag.id"
            :ref="setEditInputRef"
            v-model="editingName"
            class="tag-inline-input"
            maxlength="24"
            @keydown.enter.prevent="submitRename(tag)"
            @keydown.esc.prevent="editingTagId = null"
            @blur="submitRename(tag)"
          />
          <button
            v-else
            type="button"
            class="filter-chip"
            :class="{ 'is-active': tagId === tag.id }"
            :title="`${tag.name}（右键管理）`"
            @click="selectTag(tag.id)"
            @contextmenu="openTagMenu(tag, $event)"
          >
            <span>{{ tag.name }}</span>
            <span v-if="tag.bookCount > 0" class="chip-count">{{ tag.bookCount }}</span>
          </button>
        </template>

        <input
          v-if="creating"
          ref="createInputRef"
          v-model="newTagName"
          class="tag-inline-input"
          placeholder="标签名"
          maxlength="24"
          @keydown.enter.prevent="submitCreate"
          @keydown.esc.prevent="creating = false"
          @blur="submitCreate"
        />
        <button
          v-else
          type="button"
          class="filter-add-btn"
          title="新建标签"
          aria-label="新建标签"
          @click="startCreate"
        >
          <Plus :size="12.5" :stroke-width="1.7" />
          <span>标签</span>
        </button>
      </div>
    </div>

    <div class="filter-controls">
      <select
        class="sort-select"
        :value="sortBy"
        aria-label="排序方式"
        @change="emit('update:sortBy', ($event.target as HTMLSelectElement).value as BookSortBy)"
      >
        <option value="recent">最近阅读</option>
        <option value="added">最近添加</option>
        <option value="title">书名</option>
        <option value="progress">阅读进度</option>
      </select>

      <button
        type="button"
        class="batch-toggle-btn"
        :class="{ 'is-active': batchMode }"
        :title="batchMode ? '退出批量整理' : '批量整理书籍'"
        @click="emit('toggleBatch')"
      >
        <CheckSquare :size="13" :stroke-width="1.6" />
        <span>{{ batchMode ? "完成整理" : "整理" }}</span>
      </button>

      <div class="view-switch" role="group" aria-label="视图切换">
        <button
          type="button"
          class="view-btn"
          :class="{ 'is-active': viewMode === 'grid' }"
          title="网格视图"
          aria-label="网格视图"
          @click="emit('update:viewMode', 'grid')"
        >
          <LayoutGrid :size="14" :stroke-width="1.6" />
        </button>
        <button
          type="button"
          class="view-btn"
          :class="{ 'is-active': viewMode === 'list' }"
          title="列表视图"
          aria-label="列表视图"
          @click="emit('update:viewMode', 'list')"
        >
          <List :size="14" :stroke-width="1.6" />
        </button>
      </div>
    </div>

    <Teleport to="body">
      <div
        v-if="tagMenu"
        class="tag-menu"
        :style="{ left: `${tagMenu.x}px`, top: `${tagMenu.y}px` }"
        @click.stop
      >
        <button type="button" class="tag-menu-item" @click="startRename(tagMenu.tag)">
          <Pencil :size="13" :stroke-width="1.6" />
          <span>重命名</span>
        </button>
        <button type="button" class="tag-menu-item is-danger" @click="handleDeleteTag(tagMenu.tag)">
          <Trash2 :size="13" :stroke-width="1.6" />
          <span>删除标签</span>
        </button>
      </div>
    </Teleport>
  </div>
</template>

<style scoped>
.filter-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
  padding: 4px 32px 9px;
  background-color: transparent;
  flex-shrink: 0;
}

.filter-scroll {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
  overflow-x: auto;
  scrollbar-width: none;
  -webkit-overflow-scrolling: touch;
}

.filter-scroll::-webkit-scrollbar {
  display: none;
}

/* iOS Segmented Control 胶囊分段器 */
.segmented-control {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 2px;
  border-radius: var(--radius-pill);
  background-color: var(--bg-surface);
  flex-shrink: 0;
}

.segmented-item {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 24px;
  padding: 0 11px;
  border-radius: var(--radius-pill);
  font-size: 12px;
  font-weight: 450;
  color: var(--text-secondary);
  white-space: nowrap;
  flex-shrink: 0;
  transition:
    background-color var(--transition-fast),
    color var(--transition-fast),
    box-shadow var(--transition-fast);
}

.segmented-item:hover {
  color: var(--text-primary);
}

.segmented-item.is-active {
  background-color: var(--bg-elevated);
  color: var(--text-primary);
  font-weight: 600;
  box-shadow: var(--shadow-segment);
}

.filter-group {
  display: flex;
  align-items: center;
  gap: 5px;
  flex-shrink: 0;
}

.filter-divider {
  width: 1px;
  height: 14px;
  background-color: var(--border-subtle);
  flex-shrink: 0;
}

.filter-chip {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 25px;
  padding: 0 11px;
  border-radius: var(--radius-pill);
  border: 1px solid transparent;
  font-size: 12px;
  color: var(--text-secondary);
  white-space: nowrap;
  flex-shrink: 0;
  transition:
    background-color var(--transition-fast),
    color var(--transition-fast),
    border-color var(--transition-fast);
}

.filter-chip:hover {
  background-color: var(--bg-hover);
  color: var(--text-primary);
}

.filter-chip.is-active {
  background-color: var(--accent-soft);
  border-color: rgba(0, 122, 255, 0.2);
  color: var(--accent);
  font-weight: 500;
}

.chip-count {
  font-size: 11px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.filter-chip.is-active .chip-count {
  color: var(--accent);
  opacity: 0.85;
}

.filter-add-btn {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  height: 25px;
  padding: 0 9px;
  border-radius: var(--radius-pill);
  border: 1px dashed var(--border-strong);
  font-size: 11.5px;
  color: var(--text-muted);
  white-space: nowrap;
  flex-shrink: 0;
  transition:
    color var(--transition-fast),
    border-color var(--transition-fast),
    background-color var(--transition-fast);
}

.filter-add-btn:hover {
  color: var(--accent);
  border-color: var(--accent);
  background-color: var(--accent-soft);
}

.tag-inline-input {
  width: 96px;
  height: 25px;
  padding: 0 10px;
  border-radius: var(--radius-pill);
  border: 1px solid var(--accent);
  background-color: var(--bg-elevated);
  font-size: 12px;
  color: var(--text-primary);
}

.filter-controls {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.sort-select {
  height: 28px;
  padding: 0 10px;
  border-radius: var(--radius-pill);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-elevated);
  color: var(--text-secondary);
  font-size: 12px;
  cursor: pointer;
  transition: border-color var(--transition-fast), color var(--transition-fast);
}

.sort-select:hover {
  border-color: var(--border-strong);
  color: var(--text-primary);
}

.batch-toggle-btn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 28px;
  padding: 0 11px;
  border-radius: var(--radius-pill);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-elevated);
  color: var(--text-secondary);
  font-size: 12px;
  white-space: nowrap;
  transition:
    border-color var(--transition-fast),
    background-color var(--transition-fast),
    color var(--transition-fast);
}

.batch-toggle-btn:hover {
  border-color: var(--border-strong);
  color: var(--text-primary);
}

.batch-toggle-btn.is-active {
  border-color: transparent;
  background-color: var(--accent);
  color: var(--accent-contrast);
  font-weight: 500;
}

.view-switch {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 2px;
  border-radius: var(--radius-pill);
  background-color: var(--bg-surface);
}

.view-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 26px;
  height: 24px;
  border-radius: var(--radius-pill);
  color: var(--text-secondary);
  transition:
    background-color var(--transition-fast),
    color var(--transition-fast),
    box-shadow var(--transition-fast);
}

.view-btn:hover {
  color: var(--text-primary);
}

.view-btn.is-active {
  background-color: var(--bg-elevated);
  color: var(--text-primary);
  box-shadow: var(--shadow-segment);
}

.tag-menu {
  position: fixed;
  z-index: var(--z-context-menu);
  width: 132px;
  padding: 5px;
  border-radius: var(--radius-md);
  border: 1px solid var(--glass-border);
  background-color: var(--glass-bg-elevated);
  backdrop-filter: var(--glass-filter);
  -webkit-backdrop-filter: var(--glass-filter);
  box-shadow: var(--shadow-float), var(--glass-inner-border);
  overflow: hidden;
}

.tag-menu-item {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  height: 30px;
  padding: 0 9px;
  border-radius: var(--radius-xs);
  font-size: 12.5px;
  color: var(--text-primary);
  text-align: left;
  transition: background-color var(--transition-fast), color var(--transition-fast);
}

.tag-menu-item:hover {
  background-color: var(--accent);
  color: var(--accent-contrast);
}

.tag-menu-item.is-danger {
  color: var(--danger);
}

.tag-menu-item.is-danger:hover {
  background-color: var(--danger);
  color: #ffffff;
}

@media (max-width: 639px) {
  .filter-bar {
    flex-direction: column;
    align-items: stretch;
    gap: 8px;
    padding: 4px calc(12px + var(--safe-right)) 10px calc(12px + var(--safe-left));
  }

  .filter-scroll {
    width: 100%;
    padding: 1px 0;
  }

  .segmented-item {
    height: 26px;
    padding: 0 10px;
  }

  .filter-chip,
  .filter-add-btn {
    height: 27px;
  }

  .tag-inline-input {
    height: 30px;
    font-size: 16px;
  }

  .filter-controls {
    width: 100%;
    justify-content: space-between;
  }

  .sort-select {
    height: 30px;
    font-size: 16px;
  }

  .batch-toggle-btn {
    height: 30px;
    margin-left: auto;
  }
}
</style>
