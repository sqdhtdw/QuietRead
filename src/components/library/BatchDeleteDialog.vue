<script setup lang="ts">
import { ref, watch } from "vue";
import { X } from "lucide-vue-next";

const props = defineProps<{
  open: boolean;
  count: number;
  busy?: boolean;
}>();

const emit = defineEmits<{
  close: [];
  confirm: [deleteLocalCache: boolean];
}>();

const deleteLocalCache = ref(true);

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      deleteLocalCache.value = true;
    }
  },
);
</script>

<template>
  <div v-if="open" class="modal-backdrop" @click.self="!busy && emit('close')">
    <section class="modal-card" role="dialog" aria-modal="true" aria-label="批量移出书架">
      <header class="modal-header">
        <h2 class="modal-title">批量移出书架</h2>
        <button
          type="button"
          class="icon-btn"
          :disabled="busy"
          aria-label="关闭"
          @click="emit('close')"
        >
          <X :size="15" :stroke-width="1.6" />
        </button>
      </header>

      <div class="modal-body">
        <p class="confirm-text">
          确定将选中的 <strong>{{ count }}</strong> 本书籍移出书架吗？将同步移除书签、高亮标注与 AI 对话记录，绝不会删除您磁盘上的原始电子书文件。
        </p>

        <label class="cache-check-row">
          <input v-model="deleteLocalCache" type="checkbox" class="cache-check" :disabled="busy" />
          <span>同时删除本地缓存文件（应用目录内的 TXT/EPUB 副本与封面）</span>
        </label>
      </div>

      <footer class="modal-footer">
        <button type="button" class="btn" :disabled="busy" @click="emit('close')">取消</button>
        <button
          type="button"
          class="btn btn-danger"
          :disabled="busy"
          @click="emit('confirm', deleteLocalCache)"
        >
          {{ busy ? "移除中…" : `确认移出（${count} 本）` }}
        </button>
      </footer>
    </section>
  </div>
</template>

<style scoped>
.modal-backdrop {
  position: fixed;
  inset: 0;
  z-index: 75;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: calc(20px + var(--safe-top)) calc(16px + var(--safe-right))
    calc(20px + var(--safe-bottom)) calc(16px + var(--safe-left));
  background-color: var(--backdrop-dim);
}

.modal-card {
  width: 100%;
  max-width: 420px;
  border-radius: var(--radius-md);
  border: 1px solid var(--border-strong);
  background-color: var(--bg-elevated);
  box-shadow: var(--shadow-subtle);
  overflow: hidden;
}

.modal-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  height: 44px;
  padding: 0 10px 0 18px;
  border-bottom: 1px solid var(--border-subtle);
}

.modal-title {
  margin: 0;
  font-size: 14px;
  font-weight: 500;
}

.modal-body {
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 18px;
}

.confirm-text {
  margin: 0;
  font-size: 13px;
  line-height: 1.6;
  color: var(--text-primary);
}

.cache-check-row {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 10px 12px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-secondary);
  cursor: pointer;
}

.cache-check {
  margin-top: 2px;
  accent-color: var(--accent);
  cursor: pointer;
}

.modal-footer {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 8px;
  padding: 0 18px 16px;
}

.btn-danger {
  border-color: var(--danger);
  background-color: var(--danger);
  color: #ffffff;
}

.btn-danger:hover:not(:disabled) {
  opacity: 0.92;
}
</style>
