<script setup lang="ts">
import { X } from "lucide-vue-next";

defineProps<{
  open: boolean;
  title: string;
  side?: "left" | "right";
  width?: number;
}>();

const emit = defineEmits<{
  close: [];
}>();
</script>

<template>
  <Transition name="drawer-fade">
    <div v-if="open" class="drawer-layer" @click.self="emit('close')">
      <aside
        class="drawer-panel"
        :class="side === 'left' ? 'is-left' : 'is-right'"
        :style="{ width: `${width ?? 320}px` }"
        role="dialog"
        :aria-label="title"
      >
        <header class="drawer-header">
          <h2 class="drawer-title text-ellipsis">{{ title }}</h2>
          <div class="drawer-header-extra">
            <slot name="header-extra" />
            <button
              class="icon-btn"
              type="button"
              title="关闭 (Esc)"
              aria-label="关闭"
              @click="emit('close')"
            >
              <X :size="15" :stroke-width="1.6" />
            </button>
          </div>
        </header>
        <div class="drawer-body">
          <slot />
        </div>
      </aside>
    </div>
  </Transition>
</template>

<style scoped>
.drawer-layer {
  position: fixed;
  inset: calc(var(--titlebar-height) + var(--safe-top)) 0 0 0;
  z-index: var(--z-drawer);
  display: flex;
  background-color: var(--backdrop-dim);
  overscroll-behavior: contain;
  -webkit-touch-callout: none;
}

.drawer-panel {
  position: absolute;
  top: 8px;
  bottom: calc(8px + var(--safe-bottom));
  max-width: 88vw;
  display: flex;
  flex-direction: column;
  border-radius: var(--radius-lg);
  border: 1px solid var(--glass-border);
  background-color: var(--glass-bg-elevated);
  backdrop-filter: var(--glass-filter);
  -webkit-backdrop-filter: var(--glass-filter);
  color: var(--text-primary);
  box-shadow: var(--shadow-modal), var(--glass-inner-border);
  overflow: hidden;
  will-change: transform;
}

.drawer-panel.is-right {
  right: calc(8px + var(--safe-right));
}

.drawer-panel.is-left {
  left: calc(8px + var(--safe-left));
}

.drawer-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  height: 46px;
  padding: 0 12px 0 16px;
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.drawer-title {
  margin: 0;
  font-size: 13.5px;
  font-weight: 600;
  letter-spacing: 0.01em;
  color: var(--text-primary);
}

.drawer-header-extra {
  display: flex;
  align-items: center;
  gap: 4px;
}

.drawer-body {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overscroll-behavior: contain;
}

.drawer-fade-enter-active,
.drawer-fade-leave-active {
  transition: opacity var(--transition-drawer);
}

.drawer-fade-enter-active .drawer-panel,
.drawer-fade-leave-active .drawer-panel {
  transition: transform var(--transition-drawer);
}

.drawer-fade-enter-from,
.drawer-fade-leave-to {
  opacity: 0;
}

.drawer-fade-enter-from .drawer-panel.is-right,
.drawer-fade-leave-to .drawer-panel.is-right {
  transform: translateX(20px);
}

.drawer-fade-enter-from .drawer-panel.is-left,
.drawer-fade-leave-to .drawer-panel.is-left {
  transform: translateX(-20px);
}

@media (max-width: 639px) {
  .drawer-layer {
    inset: 0;
  }

  .drawer-panel {
    top: 0;
    bottom: 0;
    max-width: min(86vw, 340px);
    border-radius: 0;
    border-top: none;
    border-bottom: none;
    background-color: var(--bg-elevated);
    backdrop-filter: none;
    -webkit-backdrop-filter: none;
  }

  .drawer-panel.is-left {
    left: 0;
    right: auto;
    border-left: none;
    border-top-right-radius: var(--radius-lg);
    border-bottom-right-radius: var(--radius-lg);
    padding-left: var(--safe-left);
  }

  .drawer-panel.is-right {
    right: 0;
    left: auto;
    border-right: none;
    border-top-left-radius: var(--radius-lg);
    border-bottom-left-radius: var(--radius-lg);
    padding-right: var(--safe-right);
  }

  .drawer-header {
    height: auto;
    min-height: calc(48px + var(--safe-top));
    padding: calc(var(--safe-top) + 6px) 12px 10px 16px;
  }

  .drawer-body {
    padding-bottom: var(--safe-bottom);
  }

  .drawer-fade-enter-from .drawer-panel.is-left,
  .drawer-fade-leave-to .drawer-panel.is-left {
    transform: translateX(-100%);
  }

  .drawer-fade-enter-from .drawer-panel.is-right,
  .drawer-fade-leave-to .drawer-panel.is-right {
    transform: translateX(100%);
  }
}
</style>
