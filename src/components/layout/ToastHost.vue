<script setup lang="ts">
import { AlertCircle, Check, Info } from "lucide-vue-next";
import { toastStore, type ToastMessage } from "@/stores/toast";

function handleAction(item: ToastMessage) {
  const fn = item.action?.onClick;
  toastStore.dismiss(item.id);
  fn?.();
}
</script>

<template>
  <div class="toast-host" aria-live="polite">
    <TransitionGroup name="toast">
      <div
        v-for="item in toastStore.items"
        :key="item.id"
        class="toast-item"
        :class="`is-${item.kind}`"
        @click="toastStore.dismiss(item.id)"
      >
        <Check v-if="item.kind === 'success'" :size="14" :stroke-width="1.8" class="toast-icon" />
        <AlertCircle
          v-else-if="item.kind === 'error'"
          :size="14"
          :stroke-width="1.8"
          class="toast-icon"
        />
        <Info v-else :size="14" :stroke-width="1.8" class="toast-icon" />
        <span class="toast-text">{{ item.text }}</span>
        <button
          v-if="item.action"
          type="button"
          class="toast-action-btn"
          @click.stop="handleAction(item)"
        >
          {{ item.action.label }}
        </button>
      </div>
    </TransitionGroup>
  </div>
</template>

<style scoped>
.toast-host {
  position: fixed;
  left: 50%;
  bottom: calc(24px + var(--safe-bottom));
  transform: translateX(-50%);
  z-index: var(--z-toast);
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  max-width: calc(100vw - 24px - var(--safe-left) - var(--safe-right));
  pointer-events: none;
}

.toast-item {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  max-width: min(460px, calc(100vw - 24px));
  padding: 9px 16px;
  border-radius: var(--radius-pill);
  border: 1px solid var(--glass-border);
  background-color: var(--glass-bg-elevated);
  backdrop-filter: var(--glass-filter);
  -webkit-backdrop-filter: var(--glass-filter);
  color: var(--text-primary);
  font-size: 13px;
  font-weight: 450;
  box-shadow: var(--shadow-float), var(--glass-inner-border);
  overflow: hidden;
  pointer-events: auto;
  cursor: pointer;
}

.toast-icon {
  flex-shrink: 0;
  color: var(--accent);
}

.toast-item.is-error {
  border-color: rgba(255, 59, 48, 0.42);
}

.toast-item.is-error .toast-icon {
  color: var(--danger);
}

.toast-text {
  line-height: 1.4;
  word-break: break-word;
}

.toast-action-btn {
  flex-shrink: 0;
  height: 24px;
  padding: 0 10px;
  margin-left: 4px;
  border-radius: var(--radius-pill);
  border: none;
  background-color: var(--accent);
  color: var(--accent-contrast);
  font-size: 12px;
  font-weight: 500;
  line-height: 1;
  white-space: nowrap;
  transition: background-color var(--transition-fast), transform var(--transition-fast);
}

.toast-action-btn:hover {
  background-color: var(--accent-hover);
}

.toast-enter-active,
.toast-leave-active {
  transition: opacity 180ms cubic-bezier(0.22, 1, 0.36, 1),
    transform 180ms cubic-bezier(0.22, 1, 0.36, 1);
}

.toast-enter-from,
.toast-leave-to {
  opacity: 0;
  transform: translateY(8px) scale(0.96);
}
</style>
