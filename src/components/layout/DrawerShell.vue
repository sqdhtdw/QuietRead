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
  inset: var(--titlebar-height) 0 0 0;
  z-index: var(--z-drawer);
  display: flex;
  background-color: var(--backdrop-dim);
}

.drawer-panel {
  position: absolute;
  top: 8px;
  bottom: 8px;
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
  right: 8px;
}

.drawer-panel.is-left {
  left: 8px;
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
</style>
