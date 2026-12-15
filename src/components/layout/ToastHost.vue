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
  bottom: 24px;
  transform: translateX(-50%);
  z-index: 80;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  pointer-events: none;
}

.toast-item {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  max-width: 440px;
  padding: 8px 14px;
  border-radius: var(--radius-md);
  border: 1px solid var(--border-strong);
  background-color: var(--bg-elevated);
  color: var(--text-primary);
  font-size: 13px;
  box-shadow: var(--shadow-subtle);
  pointer-events: auto;
  cursor: pointer;
}

.toast-icon {
  flex-shrink: 0;
  color: var(--text-secondary);
}

.toast-item.is-error {
  border-color: var(--danger);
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
  height: 22px;
  padding: 0 8px;
  margin-left: 2px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-strong);
  background-color: var(--bg-surface);
  color: var(--text-primary);
  font-size: 12px;
  line-height: 1;
  white-space: nowrap;
  transition: background-color var(--transition-fast), border-color var(--transition-fast);
}

.toast-action-btn:hover {
  background-color: var(--bg-active);
  border-color: var(--accent);
}

.toast-enter-active,
.toast-leave-active {
  transition: opacity 150ms ease, transform 150ms ease;
}

.toast-enter-from,
.toast-leave-to {
  opacity: 0;
  transform: translateY(6px);
}
</style>
