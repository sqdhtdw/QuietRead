<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { BookOpen, Copy, Minus, Square, X } from "lucide-vue-next";
import { isDesktopPlatform } from "@/utils/platform";

defineProps<{
  title?: string;
  subtle?: boolean;
  glass?: boolean;
  mobileStackCenter?: boolean;
}>();

const showDesktopWindowControls = isDesktopPlatform();

function getSafeCurrentWindow() {
  try {
    return getCurrentWindow();
  } catch {
    return null;
  }
}

const isMaximized = ref(false);
let unlistenResize: (() => void) | null = null;

async function syncMaximized() {
  try {
    const appWindow = getSafeCurrentWindow();
    if (!appWindow) return;
    isMaximized.value = await appWindow.isMaximized();
  } catch {
    // 忽略非 Tauri 环境
  }
}

async function handleMinimize() {
  try {
    await getSafeCurrentWindow()?.minimize();
  } catch {
    // 忽略非 Tauri 环境
  }
}

async function handleToggleMaximize() {
  try {
    const appWindow = getSafeCurrentWindow();
    if (!appWindow) return;
    await appWindow.toggleMaximize();
    await syncMaximized();
  } catch {
    // 忽略非 Tauri 环境
  }
}

async function handleClose() {
  try {
    await getSafeCurrentWindow()?.close();
  } catch {
    // 忽略非 Tauri 环境
  }
}

onMounted(async () => {
  if (!showDesktopWindowControls) return;
  await syncMaximized();
  try {
    const appWindow = getSafeCurrentWindow();
    if (!appWindow) return;
    unlistenResize = await appWindow.onResized(() => {
      void syncMaximized();
    });
  } catch {
    // 忽略非 Tauri 环境
  }
});

onBeforeUnmount(() => {
  unlistenResize?.();
});
</script>

<template>
  <header
    class="titlebar"
    :class="{
      'is-subtle': subtle,
      'is-glass': glass,
      'is-mobile-stacked': mobileStackCenter,
    }"
    data-tauri-drag-region
  >
    <div class="titlebar-left" data-tauri-drag-region>
      <slot name="left">
        <div class="titlebar-brand" data-tauri-drag-region>
          <BookOpen :size="15" :stroke-width="1.6" />
          <span class="titlebar-name" data-tauri-drag-region>{{ title ?? "QuietRead" }}</span>
        </div>
      </slot>
    </div>

    <div class="titlebar-center" data-tauri-drag-region>
      <slot name="center" />
    </div>

    <div class="titlebar-right" data-tauri-drag-region>
      <div class="titlebar-tools" data-tauri-drag-region>
        <slot name="right" />
      </div>
      <div v-if="showDesktopWindowControls" class="titlebar-win-controls">
        <button
          class="win-btn"
          type="button"
          title="最小化"
          aria-label="最小化"
          @click="handleMinimize"
        >
          <Minus :size="14" :stroke-width="1.6" />
        </button>
        <button
          class="win-btn"
          type="button"
          :title="isMaximized ? '还原' : '最大化'"
          :aria-label="isMaximized ? '还原' : '最大化'"
          @click="handleToggleMaximize"
        >
          <Copy v-if="isMaximized" :size="12" :stroke-width="1.6" />
          <Square v-else :size="12" :stroke-width="1.6" />
        </button>
        <button
          class="win-btn win-btn-close"
          type="button"
          title="关闭"
          aria-label="关闭"
          @click="handleClose"
        >
          <X :size="14" :stroke-width="1.6" />
        </button>
      </div>
    </div>
  </header>
</template>

<style scoped>
.titlebar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  height: var(--titlebar-height);
  padding-left: 16px;
  border-bottom: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  flex-shrink: 0;
  user-select: none;
}

.titlebar.is-glass {
  background-color: transparent;
  border-bottom-color: transparent;
}

.titlebar.is-subtle {
  border-bottom-color: var(--border-subtle);
}

.titlebar-left {
  display: flex;
  align-items: center;
  height: 100%;
  min-width: 0;
  flex: 1 1 0;
}

.titlebar-center {
  display: flex;
  align-items: center;
  justify-content: center;
  height: 100%;
  min-width: 0;
}

.titlebar-right {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  height: 100%;
  flex: 1 1 0;
  min-width: 0;
}

.titlebar-tools {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 100%;
  padding-right: 8px;
}

.titlebar-brand {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--text-primary);
  font-size: 13.5px;
  font-weight: 600;
  letter-spacing: -0.01em;
}

.titlebar-name {
  line-height: 1;
}

.titlebar-win-controls {
  display: flex;
  align-items: stretch;
  height: 100%;
  flex-shrink: 0;
}

.win-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 44px;
  height: 100%;
  color: var(--text-secondary);
  transition: background-color var(--transition-fast), color var(--transition-fast);
}

.win-btn:hover {
  background-color: var(--bg-hover);
  color: var(--text-primary);
}

.win-btn-close:hover {
  background-color: var(--danger);
  color: #ffffff;
}

@media (max-width: 639px) {
  .titlebar {
    gap: 8px;
    padding-left: calc(12px + var(--safe-left));
    padding-right: calc(12px + var(--safe-right));
  }

  .titlebar-win-controls {
    display: none;
  }

  .titlebar:not(.is-mobile-stacked) .titlebar-left {
    flex: 1 1 0;
    min-width: 0;
  }

  .titlebar:not(.is-mobile-stacked) .titlebar-center {
    display: none;
  }

  .titlebar:not(.is-mobile-stacked) .titlebar-right {
    flex: 0 0 auto;
    max-width: calc(100% - 44px);
    min-width: 0;
  }

  .titlebar:not(.is-mobile-stacked) .titlebar-tools {
    padding-right: 0;
    gap: 2px;
    overflow-x: auto;
    scrollbar-width: none;
    -webkit-overflow-scrolling: touch;
  }

  .titlebar:not(.is-mobile-stacked) .titlebar-tools::-webkit-scrollbar {
    display: none;
  }

  .titlebar-tools {
    padding-right: 0;
    gap: 6px;
  }

  .titlebar.is-mobile-stacked {
    flex-wrap: wrap;
    height: auto;
    min-height: 46px;
    padding: 6px calc(12px + var(--safe-right)) 8px calc(12px + var(--safe-left));
    row-gap: 8px;
  }

  .titlebar.is-mobile-stacked .titlebar-left {
    order: 1;
    flex: 1 1 auto;
    height: 36px;
    min-width: 0;
  }

  .titlebar.is-mobile-stacked .titlebar-right {
    order: 2;
    flex: 0 0 auto;
    height: 36px;
  }

  .titlebar.is-mobile-stacked .titlebar-center {
    order: 3;
    flex: 0 0 100%;
    width: 100%;
    height: auto;
    justify-content: stretch;
  }
}
</style>
