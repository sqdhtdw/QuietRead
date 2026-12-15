<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import {
  CheckCheck,
  FolderInput,
  Plus,
  RotateCcw,
  Trash2,
  X,
} from "lucide-vue-next";
import type { ShelfGroupItem } from "@/types";

const props = defineProps<{
  selectedCount: number;
  visibleCount: number;
  groups: ShelfGroupItem[];
}>();

const emit = defineEmits<{
  selectAll: [];
  clearSelection: [];
  moveToGroup: [groupName: string];
  markFinished: [];
  markUnread: [];
  remove: [];
  exit: [];
}>();

const groupPopoverOpen = ref(false);
const newGroupDraft = ref("");
const hasSelection = computed(() => props.selectedCount > 0);
const allSelected = computed(
  () => props.visibleCount > 0 && props.selectedCount >= props.visibleCount,
);

function pickGroup(name: string) {
  groupPopoverOpen.value = false;
  newGroupDraft.value = "";
  emit("moveToGroup", name);
}

function submitNewGroupMove() {
  const trimmed = newGroupDraft.value.trim();
  if (!trimmed) return;
  pickGroup(trimmed);
}

function closePopover() {
  groupPopoverOpen.value = false;
}

onMounted(() => {
  window.addEventListener("click", closePopover);
});

onBeforeUnmount(() => {
  window.removeEventListener("click", closePopover);
});
</script>

<template>
  <div class="batch-bar" role="region" aria-label="批量整理操作栏">
    <div class="batch-left">
      <span class="batch-count">已选 {{ selectedCount }} / {{ visibleCount }} 本</span>
      <button
        type="button"
        class="batch-link"
        :disabled="visibleCount === 0"
        @click="allSelected ? emit('clearSelection') : emit('selectAll')"
      >
        {{ allSelected ? "取消全选" : "全选当前" }}
      </button>
      <span class="batch-hint">提示：按住 Shift 点击可连续多选</span>
    </div>

    <div class="batch-actions">
      <div class="popover-anchor" @click.stop>
        <button
          type="button"
          class="btn batch-btn"
          :disabled="!hasSelection"
          @click="groupPopoverOpen = !groupPopoverOpen"
        >
          <FolderInput :size="13" :stroke-width="1.6" />
          <span>移动到分组</span>
        </button>

        <div v-if="groupPopoverOpen" class="group-popover" role="menu">
          <button type="button" class="popover-item" @click="pickGroup('')">
            未分组
          </button>
          <button
            v-for="g in groups"
            :key="g.name"
            type="button"
            class="popover-item"
            @click="pickGroup(g.name)"
          >
            <span class="text-ellipsis">{{ g.name }}</span>
            <span class="popover-count">{{ g.bookCount }}</span>
          </button>
          <div class="popover-sep" />
          <form class="popover-new-form" @submit.prevent="submitNewGroupMove">
            <input
              v-model="newGroupDraft"
              type="text"
              class="popover-input"
              placeholder="新建分组并移入…"
              maxlength="30"
            />
            <button
              type="submit"
              class="icon-btn popover-add-btn"
              title="新建并移入"
              :disabled="!newGroupDraft.trim()"
            >
              <Plus :size="13" :stroke-width="1.7" />
            </button>
          </form>
        </div>
      </div>

      <button
        type="button"
        class="btn batch-btn"
        :disabled="!hasSelection"
        @click="emit('markFinished')"
      >
        <CheckCheck :size="13" :stroke-width="1.6" />
        <span>标为已读完</span>
      </button>

      <button
        type="button"
        class="btn batch-btn"
        :disabled="!hasSelection"
        @click="emit('markUnread')"
      >
        <RotateCcw :size="13" :stroke-width="1.6" />
        <span>重置未读</span>
      </button>

      <button
        type="button"
        class="btn batch-btn is-danger"
        :disabled="!hasSelection"
        @click="emit('remove')"
      >
        <Trash2 :size="13" :stroke-width="1.6" />
        <span>批量移除</span>
      </button>

      <button
        type="button"
        class="icon-btn batch-close"
        title="退出批量整理 (Esc)"
        aria-label="退出批量整理"
        @click="emit('exit')"
      >
        <X :size="14" :stroke-width="1.6" />
      </button>
    </div>
  </div>
</template>

<style scoped>
.batch-bar {
  position: fixed;
  left: 50%;
  bottom: calc(18px + var(--safe-bottom));
  transform: translateX(-50%);
  z-index: var(--z-reader-chrome);
  width: min(920px, calc(100vw - 48px));
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 16px;
  border-radius: var(--radius-lg);
  border: 1px solid var(--glass-border);
  background-color: var(--glass-bg-elevated);
  backdrop-filter: var(--glass-filter);
  -webkit-backdrop-filter: var(--glass-filter);
  box-shadow: var(--shadow-float), var(--glass-inner-border);
}

.batch-left {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
}

.batch-count {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--text-primary);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.batch-link {
  font-size: 12px;
  font-weight: 500;
  color: var(--accent);
  white-space: nowrap;
}

.batch-link:hover:not(:disabled) {
  text-decoration: underline;
}

.batch-link:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}

.batch-hint {
  font-size: 11.5px;
  color: var(--text-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.batch-actions {
  display: flex;
  align-items: center;
  gap: 7px;
  flex-shrink: 0;
}

.batch-btn {
  height: 28px;
  padding: 0 11px;
  border-radius: var(--radius-pill);
  font-size: 12px;
}

.batch-btn.is-danger {
  color: var(--danger);
}

.batch-btn.is-danger:hover:not(:disabled) {
  border-color: var(--danger);
}

.batch-close {
  width: 28px;
  height: 28px;
  border-radius: var(--radius-pill);
}

.popover-anchor {
  position: relative;
}

.group-popover {
  position: absolute;
  right: 0;
  bottom: calc(100% + 10px);
  z-index: var(--z-context-menu);
  width: 216px;
  max-height: 260px;
  overflow-y: auto;
  padding: 5px;
  border-radius: var(--radius-md);
  border: 1px solid var(--glass-border);
  background-color: var(--glass-bg-elevated);
  backdrop-filter: var(--glass-filter);
  -webkit-backdrop-filter: var(--glass-filter);
  box-shadow: var(--shadow-float), var(--glass-inner-border);
}

.popover-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  width: 100%;
  height: 30px;
  padding: 0 10px;
  border-radius: var(--radius-xs);
  font-size: 12.5px;
  color: var(--text-primary);
  text-align: left;
  transition: background-color var(--transition-fast), color var(--transition-fast);
}

.popover-item:hover {
  background-color: var(--accent);
  color: var(--accent-contrast);
}

.popover-item:hover .popover-count {
  color: var(--accent-contrast);
  opacity: 0.85;
}

.popover-count {
  font-size: 11px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.popover-sep {
  height: 1px;
  margin: 4px 6px;
  background-color: var(--border-subtle);
}

.popover-new-form {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 2px 4px 4px;
}

.popover-input {
  flex: 1;
  min-width: 0;
  height: 26px;
  padding: 0 8px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-size: 12px;
}

.popover-input:focus {
  border-color: var(--accent);
}

.popover-add-btn {
  width: 26px;
  height: 26px;
  flex-shrink: 0;
}

@media (max-width: 639px) {
  .batch-bar {
    width: calc(100vw - 24px - var(--safe-left) - var(--safe-right));
    bottom: calc(12px + var(--safe-bottom));
    flex-direction: column;
    align-items: stretch;
    gap: 8px;
    padding: 10px 12px;
  }

  .batch-left {
    justify-content: space-between;
  }

  .batch-hint {
    display: none;
  }

  .batch-actions {
    width: 100%;
    overflow-x: auto;
    scrollbar-width: none;
    -webkit-overflow-scrolling: touch;
  }

  .batch-actions::-webkit-scrollbar {
    display: none;
  }

  .popover-input {
    height: 32px;
    font-size: 16px;
  }
}
</style>
