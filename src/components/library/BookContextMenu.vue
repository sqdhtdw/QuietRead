<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import {
  BookOpen,
  Check,
  CheckSquare,
  ChevronRight,
  Download,
  Filter,
  FolderInput,
  FolderOpen,
  Pencil,
  Pin,
  PinOff,
  RefreshCw,
  Trash2,
} from "lucide-vue-next";
import type { BookSummary, ShelfGroupItem } from "@/types";

const props = defineProps<{
  book: BookSummary | null;
  groups: ShelfGroupItem[];
  x: number;
  y: number;
}>();

const emit = defineEmits<{
  close: [];
  open: [book: BookSummary];
  togglePin: [book: BookSummary];
  edit: [book: BookSummary];
  moveGroup: [book: BookSummary, groupName: string];
  startBatch: [book: BookSummary];
  updateSerial: [book: BookSummary];
  reparse: [book: BookSummary];
  purify: [book: BookSummary];
  reveal: [book: BookSummary];
  delete: [book: BookSummary];
}>();

const MENU_WIDTH = 178;
const SUBMENU_WIDTH = 164;
const SUBMENU_BRIDGE_GAP = 10;
const SUBMENU_CLOSE_DELAY_MS = 180;

const groupSubOpen = ref(false);
const groupSubPinned = ref(false);
let subCloseTimer: number | null = null;

function cancelSubClose() {
  if (subCloseTimer !== null) {
    window.clearTimeout(subCloseTimer);
    subCloseTimer = null;
  }
}

function resetSubMenu() {
  cancelSubClose();
  groupSubOpen.value = false;
  groupSubPinned.value = false;
}

function openGroupSub() {
  cancelSubClose();
  groupSubOpen.value = true;
}

function scheduleCloseGroupSub() {
  if (groupSubPinned.value) return;
  cancelSubClose();
  subCloseTimer = window.setTimeout(() => {
    subCloseTimer = null;
    groupSubOpen.value = false;
  }, SUBMENU_CLOSE_DELAY_MS);
}

function handleTriggerClick() {
  cancelSubClose();
  if (groupSubPinned.value) {
    groupSubPinned.value = false;
    groupSubOpen.value = false;
  } else {
    groupSubPinned.value = true;
    groupSubOpen.value = true;
  }
}

function handleSelectGroup(book: BookSummary, groupName: string) {
  resetSubMenu();
  emit("moveGroup", book, groupName);
}

watch(
  () => props.book,
  () => {
    resetSubMenu();
  },
);

const menuPos = computed(() => {
  const menuH = props.book?.externalSourceKey ? 348 : 316;
  const left = Math.max(8, Math.min(props.x, window.innerWidth - MENU_WIDTH - 8));
  const top = Math.max(8, Math.min(props.y, window.innerHeight - menuH - 8));
  return { left, top };
});

const menuStyle = computed(() => ({
  left: `${menuPos.value.left}px`,
  top: `${menuPos.value.top}px`,
}));

const openSubLeft = computed(() => {
  const rightSpace = window.innerWidth - (menuPos.value.left + MENU_WIDTH);
  return rightSpace < SUBMENU_WIDTH + SUBMENU_BRIDGE_GAP + 8;
});

function handleClose() {
  resetSubMenu();
  emit("close");
}

function handleKeyDown(event: KeyboardEvent) {
  if (event.key === "Escape") {
    handleClose();
  }
}

onMounted(() => {
  window.addEventListener("keydown", handleKeyDown);
});

onBeforeUnmount(() => {
  cancelSubClose();
  window.removeEventListener("keydown", handleKeyDown);
});
</script>

<template>
  <Teleport to="body">
    <div v-if="book" class="menu-backdrop" @click="handleClose" @contextmenu.prevent="handleClose">
      <div class="context-menu" :style="menuStyle" role="menu" @click.stop>
      <button type="button" class="menu-item" role="menuitem" @click="emit('open', book)">
        <BookOpen :size="14" :stroke-width="1.6" />
        <span>开始阅读</span>
      </button>
      <button type="button" class="menu-item" role="menuitem" @click="emit('togglePin', book)">
        <PinOff v-if="book.isPinned" :size="14" :stroke-width="1.6" />
        <Pin v-else :size="14" :stroke-width="1.6" />
        <span>{{ book.isPinned ? "取消置顶" : "置顶书籍" }}</span>
      </button>
      <button type="button" class="menu-item" role="menuitem" @click="emit('edit', book)">
        <Pencil :size="14" :stroke-width="1.6" />
        <span>编辑信息</span>
      </button>
      <div
        class="menu-sub-wrap"
        @mouseenter="openGroupSub"
        @mouseleave="scheduleCloseGroupSub"
      >
        <button
          type="button"
          class="menu-item menu-sub-trigger"
          :class="{ 'is-open': groupSubOpen }"
          role="menuitem"
          aria-haspopup="menu"
          :aria-expanded="groupSubOpen"
          @click.stop="handleTriggerClick"
        >
          <FolderInput :size="14" :stroke-width="1.6" />
          <span class="menu-sub-label">移动到分组</span>
          <ChevronRight :size="13" :stroke-width="1.6" class="menu-sub-arrow" />
        </button>
        <div
          v-if="groupSubOpen"
          class="submenu-bridge"
          :class="{ 'is-left': openSubLeft }"
          @mouseenter="openGroupSub"
          @mouseleave="scheduleCloseGroupSub"
        >
          <div class="submenu" role="menu">
            <button
              type="button"
              class="menu-item"
              role="menuitem"
              @click.stop="handleSelectGroup(book, '')"
            >
              <span class="sub-check-slot">
                <Check v-if="!book.groupName" :size="12" :stroke-width="2" />
              </span>
              <span class="text-ellipsis">未分组</span>
            </button>
            <button
              v-for="g in groups"
              :key="g.name"
              type="button"
              class="menu-item"
              role="menuitem"
              @click.stop="handleSelectGroup(book, g.name)"
            >
              <span class="sub-check-slot">
                <Check v-if="book.groupName === g.name" :size="12" :stroke-width="2" />
              </span>
              <span class="text-ellipsis">{{ g.name }}</span>
            </button>
          </div>
        </div>
      </div>
      <button type="button" class="menu-item" role="menuitem" @click="emit('startBatch', book)">
        <CheckSquare :size="14" :stroke-width="1.6" />
        <span>多选整理</span>
      </button>
      <button
        v-if="book.externalSourceKey"
        type="button"
        class="menu-item"
        role="menuitem"
        @click="emit('updateSerial', book)"
      >
        <Download :size="14" :stroke-width="1.6" />
        <span>更新连载</span>
      </button>
      <button type="button" class="menu-item" role="menuitem" @click="emit('reparse', book)">
        <RefreshCw :size="14" :stroke-width="1.6" />
        <span>重新解析目录</span>
      </button>
      <button type="button" class="menu-item" role="menuitem" @click="emit('purify', book)">
        <Filter :size="14" :stroke-width="1.6" />
        <span>净化规则</span>
      </button>
      <button type="button" class="menu-item" role="menuitem" @click="emit('reveal', book)">
        <FolderOpen :size="14" :stroke-width="1.6" />
        <span>打开源文件位置</span>
      </button>
      <div class="menu-sep" role="separator" />
        <button
          type="button"
          class="menu-item is-danger"
          role="menuitem"
          @click="emit('delete', book)"
        >
          <Trash2 :size="14" :stroke-width="1.6" />
          <span>移出书架</span>
        </button>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.menu-backdrop {
  position: fixed;
  inset: 0;
  z-index: var(--z-context-menu);
}

.context-menu {
  position: fixed;
  width: 184px;
  padding: 5px;
  border-radius: var(--radius-md);
  border: 1px solid var(--glass-border);
  background-color: var(--glass-bg-elevated);
  backdrop-filter: var(--glass-filter);
  -webkit-backdrop-filter: var(--glass-filter);
  box-shadow: var(--shadow-float), var(--glass-inner-border);
}

.menu-sub-wrap {
  position: relative;
}

.menu-sub-label {
  flex: 1;
}

.menu-sub-arrow {
  color: var(--text-muted);
  flex-shrink: 0;
}

.menu-sub-trigger.is-open {
  background-color: var(--bg-hover);
}

/* 透明桥接外层紧贴父菜单边缘，消除水平移入二级菜单时的悬停断层 */
.submenu-bridge {
  position: absolute;
  top: -5px;
  left: calc(100% - 2px);
  padding-left: 10px;
  z-index: 2;
}

.submenu-bridge.is-left {
  left: auto;
  right: calc(100% - 2px);
  padding-left: 0;
  padding-right: 10px;
}

.submenu {
  width: 168px;
  max-height: 240px;
  overflow-y: auto;
  padding: 5px;
  border-radius: var(--radius-md);
  border: 1px solid var(--glass-border);
  background-color: var(--glass-bg-elevated);
  backdrop-filter: var(--glass-filter);
  -webkit-backdrop-filter: var(--glass-filter);
  box-shadow: var(--shadow-float), var(--glass-inner-border);
}

.sub-check-slot {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 14px;
  flex-shrink: 0;
  color: var(--accent);
}

.menu-item {
  display: flex;
  align-items: center;
  gap: 9px;
  width: 100%;
  height: 30px;
  padding: 0 10px;
  border-radius: var(--radius-xs);
  font-size: 12.5px;
  color: var(--text-primary);
  text-align: left;
  transition: background-color var(--transition-fast), color var(--transition-fast);
}

.menu-item:hover {
  background-color: var(--accent);
  color: var(--accent-contrast);
}

.menu-item:hover .menu-sub-arrow,
.menu-item:hover .sub-check-slot {
  color: var(--accent-contrast);
}

.menu-item.is-danger {
  color: var(--danger);
}

.menu-item.is-danger:hover {
  background-color: var(--danger);
  color: #ffffff;
}

.menu-sep {
  height: 1px;
  margin: 4px 6px;
  background-color: var(--border-subtle);
}
</style>
