<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted } from "vue";
import {
  BookOpen,
  Download,
  Filter,
  FolderOpen,
  Pencil,
  Pin,
  PinOff,
  RefreshCw,
  Trash2,
} from "lucide-vue-next";
import type { BookSummary } from "@/types";

const props = defineProps<{
  book: BookSummary | null;
  x: number;
  y: number;
}>();

const emit = defineEmits<{
  close: [];
  open: [book: BookSummary];
  togglePin: [book: BookSummary];
  edit: [book: BookSummary];
  updateSerial: [book: BookSummary];
  reparse: [book: BookSummary];
  purify: [book: BookSummary];
  reveal: [book: BookSummary];
  delete: [book: BookSummary];
}>();

const menuStyle = computed(() => {
  const menuW = 172;
  const menuH = props.book?.externalSourceKey ? 284 : 252;
  const left = Math.max(8, Math.min(props.x, window.innerWidth - menuW - 8));
  const top = Math.max(8, Math.min(props.y, window.innerHeight - menuH - 8));
  return { left: `${left}px`, top: `${top}px` };
});

function handleKeyDown(event: KeyboardEvent) {
  if (event.key === "Escape") {
    emit("close");
  }
}

onMounted(() => {
  window.addEventListener("keydown", handleKeyDown);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleKeyDown);
});
</script>

<template>
  <div v-if="book" class="menu-backdrop" @click="emit('close')" @contextmenu.prevent="emit('close')">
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
        <span>编辑信息与标签</span>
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
</template>

<style scoped>
.menu-backdrop {
  position: fixed;
  inset: 0;
  z-index: 60;
}

.context-menu {
  position: fixed;
  width: 172px;
  padding: 4px;
  border-radius: var(--radius-md);
  border: 1px solid var(--border-strong);
  background-color: var(--bg-elevated);
  box-shadow: var(--shadow-subtle);
}

.menu-item {
  display: flex;
  align-items: center;
  gap: 9px;
  width: 100%;
  height: 31px;
  padding: 0 10px;
  border-radius: var(--radius-sm);
  font-size: 13px;
  color: var(--text-primary);
  text-align: left;
  transition: background-color var(--transition-fast);
}

.menu-item:hover {
  background-color: var(--bg-hover);
}

.menu-item.is-danger {
  color: var(--danger);
}

.menu-sep {
  height: 1px;
  margin: 4px 6px;
  background-color: var(--border-subtle);
}
</style>
