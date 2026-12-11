<script setup lang="ts">
import { AlertCircle, Check, Info } from "lucide-vue-next";
import { toastStore } from "@/stores/toast";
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
