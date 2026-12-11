<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { BookOpen, Copy, Minus, Square, X } from "lucide-vue-next";

defineProps<{
  title?: string;
}>();

const appWindow = getCurrentWindow();
const isMaximized = ref(false);
let unlistenResize: (() => void) | null = null;

async function syncMaximized() {
  isMaximized.value = await appWindow.isMaximized();
}

async function handleMinimize() {
  await appWindow.minimize();
}

async function handleToggleMaximize() {
  await appWindow.toggleMaximize();
  await syncMaximized();
}

async function handleClose() {
  await appWindow.close();
}

onMounted(async () => {
  await syncMaximized();
  unlistenResize = await appWindow.onResized(() => {
    void syncMaximized();
  });
});

onBeforeUnmount(() => {
  unlistenResize?.();
});
</script>

<template>
  <header class="titlebar" data-tauri-drag-region>
    <div class="titlebar-brand" data-tauri-drag-region>
      <BookOpen :size="15" :stroke-width="1.6" />
      <span class="titlebar-name" data-tauri-drag-region>{{ title ?? "QuietRead" }}</span>
    </div>

    <div class="titlebar-actions">
      <button
        class="win-btn"
        type="button"
        title="最小化"
        aria-label="最小化"
        @click="handleMinimize"
      >
        <Minus :size="15" :stroke-width="1.6" />
      </button>
      <button
        class="win-btn"
        type="button"
        :title="isMaximized ? '还原' : '最大化'"
        :aria-label="isMaximized ? '还原' : '最大化'"
        @click="handleToggleMaximize"
      >
        <Copy v-if="isMaximized" :size="13" :stroke-width="1.6" />
        <Square v-else :size="13" :stroke-width="1.6" />
      </button>
      <button
        class="win-btn win-btn-close"
        type="button"
        title="关闭"
        aria-label="关闭"
        @click="handleClose"
      >
        <X :size="15" :stroke-width="1.6" />
      </button>
    </div>
  </header>
</template>

<style scoped>
.titlebar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  height: var(--titlebar-height);
  padding-left: 14px;
  border-bottom: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  flex-shrink: 0;
}

.titlebar-brand {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--text-primary);
  font-size: 13px;
  font-weight: 500;
  letter-spacing: 0.02em;
}

.titlebar-name {
  line-height: 1;
}

.titlebar-actions {
  display: flex;
  align-items: stretch;
  height: 100%;
}

.win-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 44px;
  height: 100%;
  color: var(--text-secondary);
  transition: opacity var(--transition-fast), background-color var(--transition-fast),
    color var(--transition-fast);
}

.win-btn:hover {
  background-color: var(--bg-hover);
  color: var(--text-primary);
}

.win-btn-close:hover {
  background-color: var(--danger);
  color: #faf9f6;
}
</style>
