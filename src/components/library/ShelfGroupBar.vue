<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { ArrowLeft, ArrowRight, Folder, Pencil, Plus, Trash2 } from "lucide-vue-next";
import type { ShelfGroupFilter } from "@/stores/library";
import type { ShelfGroupItem } from "@/types";

const props = defineProps<{
  groups: ShelfGroupItem[];
  activeFilter: ShelfGroupFilter;
  allCount: number;
  ungroupedCount: number;
}>();

const emit = defineEmits<{
  select: [filter: ShelfGroupFilter];
  createGroup: [name: string];
  renameGroup: [oldName: string, newName: string];
  reorderGroup: [name: string, direction: -1 | 1];
  deleteGroup: [name: string];
}>();

const creating = ref(false);
const newGroupName = ref("");
const createInputRef = ref<HTMLInputElement | null>(null);

const editingGroupName = ref<string | null>(null);
const editingDraft = ref("");
let editInputEl: HTMLInputElement | null = null;

function setEditInputRef(el: unknown) {
  editInputEl = el instanceof HTMLInputElement ? el : null;
}

const groupMenu = ref<{ group: ShelfGroupItem; index: number; x: number; y: number } | null>(null);

async function startCreate() {
  creating.value = true;
  newGroupName.value = "";
  await nextTick();
  createInputRef.value?.focus();
}

function submitCreate() {
  const name = newGroupName.value.trim();
  creating.value = false;
  newGroupName.value = "";
  if (name) {
    emit("createGroup", name);
  }
}

function openGroupMenu(group: ShelfGroupItem, index: number, event: MouseEvent) {
  event.preventDefault();
  event.stopPropagation();
  const x = Math.max(8, Math.min(event.clientX, window.innerWidth - 150));
  const y = Math.max(8, Math.min(event.clientY, window.innerHeight - 150));
  groupMenu.value = { group, index, x, y };
}

function closeGroupMenu() {
  groupMenu.value = null;
}

async function startRename(group: ShelfGroupItem) {
  closeGroupMenu();
  editingGroupName.value = group.name;
  editingDraft.value = group.name;
  await nextTick();
  editInputEl?.focus();
  editInputEl?.select();
}

function submitRename(oldName: string) {
  const next = editingDraft.value.trim();
  editingGroupName.value = null;
  if (next && next !== oldName) {
    emit("renameGroup", oldName, next);
  }
}

function moveGroup(name: string, direction: -1 | 1) {
  closeGroupMenu();
  emit("reorderGroup", name, direction);
}

function handleDelete(name: string) {
  closeGroupMenu();
  emit("deleteGroup", name);
}

function isGroupActive(name: string): boolean {
  return props.activeFilter.mode === "group" && props.activeFilter.name === name;
}

onMounted(() => {
  window.addEventListener("click", closeGroupMenu);
});

onBeforeUnmount(() => {
  window.removeEventListener("click", closeGroupMenu);
});
</script>

<template>
  <div class="group-bar" role="tablist" aria-label="书架自定义分组">
    <div class="group-scroll">
      <button
        type="button"
        role="tab"
        class="group-tab"
        :class="{ 'is-active': activeFilter.mode === 'all' }"
        :aria-selected="activeFilter.mode === 'all'"
        @click="emit('select', { mode: 'all' })"
      >
        <span>全部</span>
        <span class="group-count">{{ allCount }}</span>
      </button>

      <template v-for="(group, idx) in groups" :key="group.name">
        <input
          v-if="editingGroupName === group.name"
          :ref="setEditInputRef"
          v-model="editingDraft"
          class="group-inline-input"
          maxlength="30"
          @keydown.enter.prevent="submitRename(group.name)"
          @keydown.esc.prevent="editingGroupName = null"
          @blur="submitRename(group.name)"
        />
        <button
          v-else
          type="button"
          role="tab"
          class="group-tab"
          :class="{ 'is-active': isGroupActive(group.name) }"
          :aria-selected="isGroupActive(group.name)"
          :title="`${group.name}（右键重命名、排序或删除）`"
          @click="emit('select', { mode: 'group', name: group.name })"
          @contextmenu="openGroupMenu(group, idx, $event)"
        >
          <Folder :size="12.5" :stroke-width="1.6" class="group-icon" />
          <span>{{ group.name }}</span>
          <span class="group-count">{{ group.bookCount }}</span>
        </button>
      </template>

      <button
        type="button"
        role="tab"
        class="group-tab"
        :class="{ 'is-active': activeFilter.mode === 'ungrouped' }"
        :aria-selected="activeFilter.mode === 'ungrouped'"
        @click="emit('select', { mode: 'ungrouped' })"
      >
        <span>未分组</span>
        <span class="group-count">{{ ungroupedCount }}</span>
      </button>

      <input
        v-if="creating"
        ref="createInputRef"
        v-model="newGroupName"
        class="group-inline-input"
        placeholder="输入分组名"
        maxlength="30"
        @keydown.enter.prevent="submitCreate"
        @keydown.esc.prevent="creating = false"
        @blur="submitCreate"
      />
      <button
        v-else
        type="button"
        class="group-add-btn"
        title="新建书架分组"
        aria-label="新建分组"
        @click="void startCreate()"
      >
        <Plus :size="12.5" :stroke-width="1.7" />
        <span>新建分组</span>
      </button>
    </div>

    <Teleport to="body">
      <div
        v-if="groupMenu"
        class="group-menu"
        :style="{ left: `${groupMenu.x}px`, top: `${groupMenu.y}px` }"
        @click.stop
      >
        <button type="button" class="group-menu-item" @click="void startRename(groupMenu.group)">
          <Pencil :size="13" :stroke-width="1.6" />
          <span>重命名</span>
        </button>
        <button
          type="button"
          class="group-menu-item"
          :disabled="groupMenu.index <= 0"
          @click="moveGroup(groupMenu.group.name, -1)"
        >
          <ArrowLeft :size="13" :stroke-width="1.6" />
          <span>向前移动</span>
        </button>
        <button
          type="button"
          class="group-menu-item"
          :disabled="groupMenu.index >= groups.length - 1"
          @click="moveGroup(groupMenu.group.name, 1)"
        >
          <ArrowRight :size="13" :stroke-width="1.6" />
          <span>向后移动</span>
        </button>
        <div class="group-menu-sep" />
        <button
          type="button"
          class="group-menu-item is-danger"
          @click="handleDelete(groupMenu.group.name)"
        >
          <Trash2 :size="13" :stroke-width="1.6" />
          <span>删除分组</span>
        </button>
      </div>
    </Teleport>
  </div>
</template>

<style scoped>
.group-bar {
  display: flex;
  align-items: center;
  padding: 4px 32px 2px;
  background-color: transparent;
  flex-shrink: 0;
}

.group-scroll {
  display: flex;
  align-items: center;
  gap: 5px;
  width: 100%;
  min-width: 0;
  overflow-x: auto;
  scrollbar-width: none;
  -webkit-overflow-scrolling: touch;
  padding: 2px 0;
}

.group-scroll::-webkit-scrollbar {
  display: none;
}

.group-tab {
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 26px;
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
    box-shadow var(--transition-fast);
}

.group-tab:hover {
  background-color: var(--bg-hover);
  color: var(--text-primary);
}

.group-tab.is-active {
  background-color: var(--bg-elevated);
  border-color: var(--border-subtle);
  color: var(--text-primary);
  font-weight: 600;
  box-shadow: var(--shadow-segment);
}

.group-icon {
  color: var(--text-muted);
  flex-shrink: 0;
}

.group-tab.is-active .group-icon {
  color: var(--accent);
}

.group-count {
  font-size: 11px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.group-add-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 25px;
  padding: 0 10px;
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

.group-add-btn:hover {
  color: var(--accent);
  border-color: var(--accent);
  background-color: var(--accent-soft);
}

.group-inline-input {
  width: 112px;
  height: 26px;
  padding: 0 10px;
  border-radius: var(--radius-pill);
  border: 1px solid var(--accent);
  background-color: var(--bg-elevated);
  font-size: 12px;
  color: var(--text-primary);
  flex-shrink: 0;
}

.group-menu {
  position: fixed;
  z-index: var(--z-context-menu);
  width: 146px;
  padding: 5px;
  border-radius: var(--radius-md);
  border: 1px solid var(--glass-border);
  background-color: var(--glass-bg-elevated);
  backdrop-filter: var(--glass-filter);
  -webkit-backdrop-filter: var(--glass-filter);
  box-shadow: var(--shadow-float), var(--glass-inner-border);
  overflow: hidden;
}

.group-menu-item {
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

.group-menu-item:hover:not(:disabled) {
  background-color: var(--accent);
  color: var(--accent-contrast);
}

.group-menu-item:disabled {
  opacity: 0.38;
  cursor: not-allowed;
}

.group-menu-item.is-danger {
  color: var(--danger);
}

.group-menu-item.is-danger:hover:not(:disabled) {
  background-color: var(--danger);
  color: #ffffff;
}

.group-menu-sep {
  height: 1px;
  margin: 4px 6px;
  background-color: var(--border-subtle);
}

@media (max-width: 639px) {
  .group-bar {
    padding: 4px calc(12px + var(--safe-right)) 2px calc(12px + var(--safe-left));
  }

  .group-tab,
  .group-add-btn {
    height: 28px;
  }

  .group-inline-input {
    height: 30px;
    font-size: 16px;
  }
}
</style>
