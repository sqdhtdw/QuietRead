<script setup lang="ts">
import { X } from "lucide-vue-next";

defineProps<{
  src: string | null;
}>();

const emit = defineEmits<{
  close: [];
}>();
</script>

<template>
  <div v-if="src" class="lightbox" role="dialog" aria-modal="true" aria-label="插图预览" @click="emit('close')">
    <button
      type="button"
      class="lightbox-close"
      title="关闭 (Esc)"
      aria-label="关闭预览"
      @click.stop="emit('close')"
    >
      <X :size="18" :stroke-width="1.6" />
    </button>
    <img class="lightbox-img" :src="src" alt="插图预览" @click.stop />
  </div>
</template>

<style scoped>
.lightbox {
  position: fixed;
  inset: 0;
  z-index: 90;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: calc(32px + var(--safe-top)) calc(20px + var(--safe-right))
    calc(32px + var(--safe-bottom)) calc(20px + var(--safe-left));
  background-color: rgba(18, 18, 18, 0.86);
  overscroll-behavior: contain;
  cursor: zoom-out;
}

.lightbox-close {
  position: absolute;
  top: calc(16px + var(--safe-top));
  right: calc(16px + var(--safe-right));
  width: 34px;
  height: 34px;
  border-radius: var(--radius-sm);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: #f2f0ea;
  background-color: rgba(255, 255, 255, 0.1);
}

.lightbox-close:hover {
  background-color: rgba(255, 255, 255, 0.18);
}

.lightbox-img {
  max-width: 92vw;
  max-height: 90vh;
  object-fit: contain;
  cursor: default;
}
</style>
