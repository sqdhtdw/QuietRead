<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import {
  Cloud,
  Globe,
  Info,
  MessageSquare,
  SlidersHorizontal,
  Volume2,
  X,
} from "lucide-vue-next";
import { updaterStore } from "@/stores/updater";
import type { SettingsTabId } from "@/types";
import SettingsAboutTab from "./SettingsAboutTab.vue";
import SettingsAiTab from "./SettingsAiTab.vue";
import SettingsGeneralTab from "./SettingsGeneralTab.vue";
import SettingsSourcesTab from "./SettingsSourcesTab.vue";
import SettingsSyncTab from "./SettingsSyncTab.vue";
import SettingsTtsTab from "./SettingsTtsTab.vue";

const props = withDefaults(
  defineProps<{
    open: boolean;
    initialTab?: SettingsTabId;
  }>(),
  {
    initialTab: "general",
  },
);

const emit = defineEmits<{
  close: [];
  restored: [];
}>();

const NAV_ITEMS: { id: SettingsTabId; label: string; icon: typeof SlidersHorizontal }[] = [
  { id: "general", label: "常规与窗口", icon: SlidersHorizontal },
  { id: "sources", label: "书源与目录", icon: Globe },
  { id: "tts", label: "听书语音", icon: Volume2 },
  { id: "ai", label: "AI 小助手", icon: MessageSquare },
  { id: "sync", label: "云同步与备份", icon: Cloud },
  { id: "about", label: "关于与更新", icon: Info },
];

const activeTab = ref<SettingsTabId>(props.initialTab);
const recordingShortcut = ref(false);
const activePanelRef = ref<{ flushDrafts?: () => void } | null>(null);
const scrollEl = ref<HTMLElement | null>(null);

function switchTab(tabId: SettingsTabId) {
  if (activeTab.value === tabId) return;
  activePanelRef.value?.flushDrafts?.();
  recordingShortcut.value = false;
  activeTab.value = tabId;
  if (scrollEl.value) {
    scrollEl.value.scrollTop = 0;
  }
}

function handleClose() {
  activePanelRef.value?.flushDrafts?.();
  emit("close");
}

function handleGlobalKeyDown(event: KeyboardEvent) {
  if (props.open && event.key === "Escape" && !recordingShortcut.value) {
    handleClose();
  }
}

watch(
  () => props.open,
  (isOpen) => {
    updaterStore.clearManualNotice();
    if (isOpen) {
      activeTab.value = props.initialTab ?? "general";
      recordingShortcut.value = false;
      if (scrollEl.value) {
        scrollEl.value.scrollTop = 0;
      }
    } else {
      activePanelRef.value?.flushDrafts?.();
      recordingShortcut.value = false;
    }
  },
);

watch(
  () => props.initialTab,
  (nextTab) => {
    if (props.open && nextTab) {
      activeTab.value = nextTab;
    }
  },
);

onMounted(() => {
  window.addEventListener("keydown", handleGlobalKeyDown);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleGlobalKeyDown);
});
</script>

<template>
  <div v-if="open" class="modal-backdrop" @click.self="handleClose">
    <section class="modal-card" role="dialog" aria-modal="true" aria-label="系统设置">
      <header class="modal-header">
        <h2 class="modal-title">设置</h2>
        <button type="button" class="icon-btn" title="关闭 (Esc)" aria-label="关闭" @click="handleClose">
          <X :size="15" :stroke-width="1.6" />
        </button>
      </header>

      <div class="modal-body-split">
        <nav class="settings-nav" role="tablist" aria-label="设置分类">
          <button
            v-for="item in NAV_ITEMS"
            :key="item.id"
            type="button"
            role="tab"
            class="nav-item"
            :class="{ 'is-active': activeTab === item.id }"
            :aria-selected="activeTab === item.id"
            @click="switchTab(item.id)"
          >
            <component :is="item.icon" :size="14" :stroke-width="1.6" class="nav-icon" />
            <span>{{ item.label }}</span>
          </button>
        </nav>

        <div ref="scrollEl" class="modal-scroll">
          <SettingsGeneralTab
            v-if="activeTab === 'general'"
            ref="activePanelRef"
            @recording-change="(val) => (recordingShortcut = val)"
          />
          <SettingsSourcesTab v-else-if="activeTab === 'sources'" ref="activePanelRef" />
          <SettingsTtsTab v-else-if="activeTab === 'tts'" ref="activePanelRef" />
          <SettingsAiTab v-else-if="activeTab === 'ai'" ref="activePanelRef" />
          <SettingsSyncTab
            v-else-if="activeTab === 'sync'"
            ref="activePanelRef"
            @restored="emit('restored')"
          />
          <SettingsAboutTab v-else ref="activePanelRef" />
        </div>
      </div>
    </section>
  </div>
</template>

<style scoped>
.modal-backdrop {
  position: fixed;
  inset: 0;
  z-index: 70;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 24px;
  background-color: var(--backdrop-dim);
}

.modal-card {
  display: flex;
  flex-direction: column;
  width: 100%;
  max-width: 720px;
  height: 560px;
  max-height: 84vh;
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
  flex-shrink: 0;
}

.modal-title {
  margin: 0;
  font-size: 14px;
  font-weight: 500;
}

.modal-body-split {
  flex: 1;
  min-height: 0;
  display: flex;
}

.settings-nav {
  flex: 0 0 148px;
  width: 148px;
  padding: 12px 8px;
  border-right: 1px solid var(--border-subtle);
  background-color: var(--bg-surface);
  display: flex;
  flex-direction: column;
  gap: 2px;
  overflow-y: auto;
}

.nav-item {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  height: 34px;
  padding: 0 10px;
  border-radius: var(--radius-sm);
  font-size: 12.5px;
  color: var(--text-secondary);
  text-align: left;
  transition: background-color var(--transition-fast), color var(--transition-fast);
}

.nav-item:hover {
  background-color: var(--bg-hover);
  color: var(--text-primary);
}

.nav-item.is-active {
  background-color: var(--bg-active);
  color: var(--text-primary);
  font-weight: 500;
}

.nav-icon {
  flex-shrink: 0;
}

.modal-scroll {
  flex: 1;
  min-width: 0;
  min-height: 0;
  overflow-y: auto;
  padding: 6px 22px 22px;
}

/* 共享给 6 个设置分类子组件的克制表单基础样式 */
.modal-scroll :deep(.tab-panel) {
  display: flex;
  flex-direction: column;
}

.modal-scroll :deep(.section) {
  display: flex;
  flex-direction: column;
  gap: 11px;
  padding: 16px 0;
  border-bottom: 1px solid var(--border-subtle);
}

.modal-scroll :deep(.section:last-child) {
  border-bottom: none;
  padding-bottom: 4px;
}

.modal-scroll :deep(.section-title) {
  margin: 0;
  font-size: 12px;
  font-weight: 500;
  letter-spacing: 0.03em;
  color: var(--text-secondary);
}

.modal-scroll :deep(.section-desc) {
  margin: 0;
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-muted);
}

.modal-scroll :deep(.setting-row) {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  min-height: 26px;
}

.modal-scroll :deep(.setting-row.is-clickable) {
  cursor: pointer;
}

.modal-scroll :deep(.setting-stack) {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.modal-scroll :deep(.setting-label) {
  font-size: 13px;
  color: var(--text-primary);
}

.modal-scroll :deep(.setting-value) {
  font-size: 12px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.modal-scroll :deep(.setting-check) {
  accent-color: var(--accent);
  cursor: pointer;
}

.modal-scroll :deep(.setting-range) {
  width: 100%;
  accent-color: var(--accent);
  cursor: pointer;
}

.modal-scroll :deep(.seg-group) {
  display: inline-flex;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  overflow: hidden;
  flex-shrink: 0;
}

.modal-scroll :deep(.seg-btn) {
  height: 26px;
  padding: 0 10px;
  font-size: 12px;
  color: var(--text-secondary);
  background-color: var(--bg-page);
}

.modal-scroll :deep(.seg-btn + .seg-btn) {
  border-left: 1px solid var(--border-subtle);
}

.modal-scroll :deep(.seg-btn.is-active) {
  background-color: var(--bg-active);
  color: var(--text-primary);
  font-weight: 500;
}

.modal-scroll :deep(.boss-row) {
  display: flex;
  align-items: center;
  gap: 8px;
}

.modal-scroll :deep(.shortcut-input) {
  flex: 1;
  height: 30px;
  padding: 0 10px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-family: Consolas, "Cascadia Mono", monospace;
  font-size: 12.5px;
  cursor: pointer;
}

.modal-scroll :deep(.shortcut-input.is-recording) {
  border-color: var(--accent);
  color: var(--text-secondary);
}

.modal-scroll :deep(.preset-row) {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}

.modal-scroll :deep(.preset-label) {
  font-size: 11.5px;
  color: var(--text-muted);
}

.modal-scroll :deep(.preset-chip) {
  height: 23px;
  padding: 0 8px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  font-family: Consolas, "Cascadia Mono", monospace;
  font-size: 11px;
  color: var(--text-secondary);
}

.modal-scroll :deep(.preset-chip:hover) {
  border-color: var(--border-strong);
  color: var(--text-primary);
}

.modal-scroll :deep(.preset-chip.is-active) {
  border-color: var(--accent);
  background-color: var(--bg-active);
  color: var(--text-primary);
}

.modal-scroll :deep(.backup-actions) {
  display: flex;
  align-items: center;
  gap: 10px;
}

.modal-scroll :deep(.path-picker-row) {
  display: flex;
  align-items: center;
  gap: 6px;
}

.modal-scroll :deep(.path-grow) {
  flex: 1;
  min-width: 0;
  height: 30px;
}

.modal-scroll :deep(.info-path.is-placeholder) {
  font-family: var(--font-ui);
  color: var(--text-muted);
  user-select: none;
}

.modal-scroll :deep(.compact-btn) {
  height: 30px;
  padding: 0 10px;
  font-size: 12px;
  flex-shrink: 0;
}

.modal-scroll :deep(.field-stack) {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.modal-scroll :deep(.field-label) {
  font-size: 12px;
  color: var(--text-secondary);
}

.modal-scroll :deep(.text-input) {
  width: 100%;
  height: 30px;
  padding: 0 10px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-size: 12.5px;
}

.modal-scroll :deep(.text-input:focus) {
  border-color: var(--border-strong);
  background-color: var(--bg-elevated);
}

.modal-scroll :deep(.bridge-footer-controls) {
  display: flex;
  align-items: center;
  gap: 8px;
}

.modal-scroll :deep(.info-list) {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.modal-scroll :deep(.info-row) {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 12.5px;
}

.modal-scroll :deep(.info-key) {
  color: var(--text-secondary);
  font-size: 12.5px;
}

.modal-scroll :deep(.info-val) {
  color: var(--text-primary);
  font-variant-numeric: tabular-nums;
}

.modal-scroll :deep(.version-inline) {
  display: flex;
  align-items: center;
  gap: 8px;
}

.modal-scroll :deep(.check-update-btn) {
  height: 26px;
  padding: 0 10px;
  font-size: 12px;
  flex-shrink: 0;
}

.modal-scroll :deep(.is-spinning) {
  animation: spin 0.9s linear infinite;
}

@keyframes spin {
  from {
    transform: rotate(0deg);
  }
  to {
    transform: rotate(360deg);
  }
}

.modal-scroll :deep(.update-notice) {
  margin: -2px 0 2px;
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-secondary);
}

.modal-scroll :deep(.update-notice.is-error) {
  color: var(--danger);
}

.modal-scroll :deep(.info-path-row) {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding-top: 2px;
}

.modal-scroll :deep(.info-path-box) {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 4px 4px 4px 9px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
}

.modal-scroll :deep(.info-path) {
  flex: 1;
  min-width: 0;
  font-family: Consolas, "Cascadia Mono", monospace;
  font-size: 11.5px;
  color: var(--text-secondary);
  user-select: text;
}

.modal-scroll :deep(.copy-btn) {
  width: 24px;
  height: 24px;
  flex-shrink: 0;
}

.modal-scroll :deep(.field-grid-2) {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}

.modal-scroll :deep(.section-head-row) {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.modal-scroll :deep(.section-head-row .section-title) {
  margin: 0;
}

.modal-scroll :deep(.webdav-actions) {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.modal-scroll :deep(.collapse-row) {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.modal-scroll :deep(.collapse-toggle) {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 12px;
  color: var(--text-secondary);
  padding: 2px 0;
}

.modal-scroll :deep(.collapse-toggle:hover) {
  color: var(--text-primary);
}

.modal-scroll :deep(.reset-inline-btn) {
  font-size: 11.5px;
  color: var(--text-muted);
  padding: 2px 4px;
}

.modal-scroll :deep(.reset-inline-btn:hover) {
  color: var(--text-primary);
}

.modal-scroll :deep(.prompt-textarea) {
  width: 100%;
  padding: 7px 9px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-family: var(--font-ui);
  font-size: 12px;
  line-height: 1.55;
  resize: vertical;
}

.modal-scroll :deep(.prompt-textarea:focus) {
  outline: none;
  border-color: var(--border-strong);
}
</style>
