<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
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
const activeTabLabel = computed(
  () => NAV_ITEMS.find((item) => item.id === activeTab.value)?.label ?? "设置",
);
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
  <Teleport to="body">
    <div v-if="open" class="modal-backdrop" @click.self="handleClose">
      <section class="modal-card" role="dialog" aria-modal="true" aria-label="系统设置">
        <div class="modal-body-split">
          <aside class="settings-sidebar">
            <div class="sidebar-header">
              <h2 class="modal-title">设置</h2>
              <button
                type="button"
                class="icon-btn close-btn mobile-close-btn"
                title="关闭 (Esc)"
                aria-label="关闭"
                @click="handleClose"
              >
                <X :size="16" :stroke-width="1.7" />
              </button>
            </div>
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
                <component :is="item.icon" :size="14.5" :stroke-width="1.65" class="nav-icon" />
                <span>{{ item.label }}</span>
              </button>
            </nav>
          </aside>

          <div class="settings-main">
            <header class="modal-header">
              <span class="active-tab-heading">{{ activeTabLabel }}</span>
              <button
                type="button"
                class="icon-btn close-btn"
                title="关闭 (Esc)"
                aria-label="关闭"
                @click="handleClose"
              >
                <X :size="15" :stroke-width="1.6" />
              </button>
            </header>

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
        </div>
      </section>
    </div>
  </Teleport>
</template>

<style scoped>
.modal-backdrop {
  position: fixed;
  inset: 0;
  z-index: 70;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: calc(24px + var(--safe-top)) calc(24px + var(--safe-right))
    calc(24px + var(--safe-bottom)) calc(24px + var(--safe-left));
  background-color: var(--backdrop-dim);
  overscroll-behavior: contain;
}

.modal-card {
  display: flex;
  flex-direction: column;
  width: 100%;
  max-width: 760px;
  height: 580px;
  max-height: 85vh;
  border-radius: var(--radius-lg);
  border: 1px solid var(--glass-border);
  background-color: var(--bg-page);
  box-shadow: var(--shadow-modal), var(--glass-inner-border);
  overflow: hidden;
}

.modal-body-split {
  flex: 1;
  min-height: 0;
  display: flex;
}

/* 左侧 macOS 毛玻璃侧边导航栏 */
.settings-sidebar {
  flex: 0 0 172px;
  width: 172px;
  display: flex;
  flex-direction: column;
  border-right: 1px solid var(--glass-border);
  background-color: var(--glass-bg-sidebar);
  backdrop-filter: var(--glass-filter);
  -webkit-backdrop-filter: var(--glass-filter);
}

.sidebar-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  height: 48px;
  padding: 0 18px;
  flex-shrink: 0;
}

.mobile-close-btn {
  display: none;
}

.modal-title {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
  letter-spacing: -0.01em;
  color: var(--text-primary);
}

.settings-nav {
  flex: 1;
  min-height: 0;
  padding: 2px 10px 14px;
  display: flex;
  flex-direction: column;
  gap: 3px;
  overflow-y: auto;
  overscroll-behavior: contain;
}

.nav-item {
  display: flex;
  align-items: center;
  gap: 9px;
  width: 100%;
  height: 34px;
  padding: 0 11px;
  border-radius: var(--radius-sm);
  font-size: 13px;
  font-weight: 450;
  color: var(--text-secondary);
  text-align: left;
  transition: background-color var(--transition-fast), color var(--transition-fast);
}

.nav-item:hover {
  background-color: var(--bg-hover);
  color: var(--text-primary);
}

.nav-item.is-active {
  background-color: var(--accent);
  color: var(--accent-contrast);
  font-weight: 500;
  box-shadow: 0 1px 4px rgba(0, 122, 255, 0.24);
}

.nav-icon {
  flex-shrink: 0;
}

.settings-main {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  background-color: var(--bg-page);
}

.modal-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  height: 48px;
  padding: 0 14px 0 22px;
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.active-tab-heading {
  font-size: 14px;
  font-weight: 600;
  color: var(--text-primary);
}

.close-btn {
  border-radius: var(--radius-pill);
}

.modal-scroll {
  flex: 1;
  min-width: 0;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  padding: 16px 22px 24px;
}

/* 共享给 6 个设置分类子组件的 iOS/macOS Inset Grouped 卡片与表单样式 */
.modal-scroll :deep(.tab-panel) {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.modal-scroll :deep(.section) {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 16px 18px;
  border-radius: var(--radius-md);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-elevated);
  box-shadow: var(--shadow-subtle);
}

.modal-scroll :deep(.section-title) {
  margin: 0;
  font-size: 12.5px;
  font-weight: 600;
  letter-spacing: 0.01em;
  color: var(--text-secondary);
}

.modal-scroll :deep(.section-desc) {
  margin: 0;
  font-size: 12px;
  line-height: 1.55;
  color: var(--text-muted);
}

.modal-scroll :deep(.setting-row) {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  min-height: 28px;
}

.modal-scroll :deep(.setting-row.is-clickable) {
  cursor: pointer;
}

.modal-scroll :deep(.setting-stack) {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.modal-scroll :deep(.setting-label) {
  font-size: 13px;
  color: var(--text-primary);
}

.modal-scroll :deep(.setting-value) {
  font-size: 12px;
  font-weight: 500;
  color: var(--text-secondary);
  font-variant-numeric: tabular-nums;
}

/* 苹果胶囊 Toggle */
.modal-scroll :deep(.setting-check) {
  appearance: none;
  -webkit-appearance: none;
  position: relative;
  width: 38px;
  height: 22px;
  border-radius: var(--radius-pill);
  background-color: var(--toggle-track-off);
  cursor: pointer;
  flex-shrink: 0;
  transition: background-color 180ms ease;
}

.modal-scroll :deep(.setting-check::after) {
  content: "";
  position: absolute;
  top: 2px;
  left: 2px;
  width: 18px;
  height: 18px;
  border-radius: 50%;
  background-color: var(--toggle-thumb);
  box-shadow: 0 1px 3px rgba(0, 0, 0, 0.24);
  transition: transform 180ms cubic-bezier(0.22, 1, 0.36, 1);
}

.modal-scroll :deep(.setting-check:checked) {
  background-color: var(--accent);
}

.modal-scroll :deep(.setting-check:checked::after) {
  transform: translateX(16px);
}

.modal-scroll :deep(.setting-check:disabled) {
  opacity: 0.45;
  cursor: not-allowed;
}

/* 苹果圆形高光拇指滑块 */
.modal-scroll :deep(.setting-range) {
  appearance: none;
  -webkit-appearance: none;
  width: 100%;
  height: 20px;
  background: transparent;
  cursor: pointer;
}

.modal-scroll :deep(.setting-range::-webkit-slider-runnable-track) {
  height: 4px;
  border-radius: var(--radius-pill);
  background-color: var(--slider-track);
}

.modal-scroll :deep(.setting-range::-webkit-slider-thumb) {
  appearance: none;
  -webkit-appearance: none;
  width: 16px;
  height: 16px;
  margin-top: -6px;
  border-radius: 50%;
  background-color: #ffffff;
  border: 0.5px solid rgba(0, 0, 0, 0.12);
  box-shadow: 0 1px 4px rgba(0, 0, 0, 0.24), inset 0 1px 0 rgba(255, 255, 255, 0.9);
  transition: transform 120ms ease;
}

.modal-scroll :deep(.setting-range::-webkit-slider-thumb:hover) {
  transform: scale(1.1);
}

/* iOS Segmented Control 胶囊分段器 */
.modal-scroll :deep(.seg-group) {
  display: inline-flex;
  gap: 2px;
  padding: 2px;
  border-radius: var(--radius-pill);
  background-color: var(--bg-surface);
  flex-shrink: 0;
}

.modal-scroll :deep(.seg-btn) {
  height: 25px;
  padding: 0 11px;
  border-radius: var(--radius-pill);
  font-size: 12px;
  color: var(--text-secondary);
  background-color: transparent;
  transition:
    background-color var(--transition-fast),
    color var(--transition-fast),
    box-shadow var(--transition-fast);
}

.modal-scroll :deep(.seg-btn:hover) {
  color: var(--text-primary);
}

.modal-scroll :deep(.seg-btn.is-active) {
  background-color: var(--bg-elevated);
  color: var(--text-primary);
  font-weight: 600;
  box-shadow: var(--shadow-segment);
}

.modal-scroll :deep(.boss-row) {
  display: flex;
  align-items: center;
  gap: 8px;
}

.modal-scroll :deep(.shortcut-input) {
  flex: 1;
  height: 32px;
  padding: 0 11px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-family: Consolas, "Cascadia Mono", monospace;
  font-size: 12.5px;
  cursor: pointer;
  transition: border-color var(--transition-fast), box-shadow var(--transition-fast);
}

.modal-scroll :deep(.shortcut-input.is-recording) {
  border-color: var(--accent);
  box-shadow: 0 0 0 3px var(--accent-soft);
  color: var(--accent);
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
  height: 24px;
  padding: 0 10px;
  border-radius: var(--radius-pill);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  font-family: Consolas, "Cascadia Mono", monospace;
  font-size: 11px;
  color: var(--text-secondary);
  transition:
    border-color var(--transition-fast),
    background-color var(--transition-fast),
    color var(--transition-fast);
}

.modal-scroll :deep(.preset-chip:hover) {
  border-color: var(--border-strong);
  color: var(--text-primary);
}

.modal-scroll :deep(.preset-chip.is-active) {
  border-color: rgba(0, 122, 255, 0.25);
  background-color: var(--accent-soft);
  color: var(--accent);
  font-weight: 500;
}

.modal-scroll :deep(.backup-actions) {
  display: flex;
  align-items: center;
  gap: 10px;
}

.modal-scroll :deep(.path-picker-row) {
  display: flex;
  align-items: center;
  gap: 8px;
}

.modal-scroll :deep(.path-grow) {
  flex: 1;
  min-width: 0;
  height: 32px;
}

.modal-scroll :deep(.info-path.is-placeholder) {
  font-family: var(--font-ui);
  color: var(--text-muted);
  user-select: none;
}

.modal-scroll :deep(.compact-btn) {
  height: 32px;
  padding: 0 12px;
  border-radius: var(--radius-sm);
  font-size: 12px;
  flex-shrink: 0;
}

.modal-scroll :deep(.field-stack) {
  display: flex;
  flex-direction: column;
  gap: 5px;
}

.modal-scroll :deep(.field-label) {
  font-size: 12px;
  font-weight: 500;
  color: var(--text-secondary);
}

.modal-scroll :deep(.text-input) {
  width: 100%;
  height: 32px;
  padding: 0 11px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-size: 12.5px;
  transition:
    border-color var(--transition-fast),
    background-color var(--transition-fast),
    box-shadow var(--transition-fast);
}

.modal-scroll :deep(.text-input:focus) {
  outline: none;
  border-color: var(--accent);
  background-color: var(--bg-elevated);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.modal-scroll :deep(.bridge-footer-controls) {
  display: flex;
  align-items: center;
  gap: 8px;
}

.modal-scroll :deep(.info-list) {
  display: flex;
  flex-direction: column;
  gap: 10px;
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
  font-weight: 500;
  font-variant-numeric: tabular-nums;
}

.modal-scroll :deep(.version-inline) {
  display: flex;
  align-items: center;
  gap: 8px;
}

.modal-scroll :deep(.check-update-btn) {
  height: 28px;
  padding: 0 12px;
  border-radius: var(--radius-pill);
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
  gap: 5px;
  padding-top: 2px;
}

.modal-scroll :deep(.info-path-box) {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 4px 5px 4px 11px;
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
  gap: 10px;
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
  font-weight: 500;
  color: var(--text-secondary);
  padding: 2px 0;
}

.modal-scroll :deep(.collapse-toggle:hover) {
  color: var(--text-primary);
}

.modal-scroll :deep(.reset-inline-btn) {
  font-size: 11.5px;
  color: var(--accent);
  padding: 2px 6px;
  border-radius: var(--radius-pill);
}

.modal-scroll :deep(.reset-inline-btn:hover) {
  background-color: var(--accent-soft);
}

.modal-scroll :deep(.prompt-textarea) {
  width: 100%;
  padding: 8px 10px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-family: var(--font-ui);
  font-size: 12px;
  line-height: 1.55;
  resize: vertical;
  transition: border-color var(--transition-fast), box-shadow var(--transition-fast);
}

.modal-scroll :deep(.prompt-textarea:focus) {
  outline: none;
  border-color: var(--accent);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

@media (max-width: 639px) {
  .modal-backdrop {
    padding: 0;
  }

  .modal-card {
    max-width: none;
    width: 100%;
    height: 100%;
    max-height: none;
    border: none;
    border-radius: 0;
  }

  .modal-body-split {
    flex-direction: column;
  }

  .settings-sidebar {
    flex: 0 0 auto;
    width: 100%;
    padding-top: var(--safe-top);
    padding-left: var(--safe-left);
    padding-right: var(--safe-right);
    border-right: none;
    border-bottom: 1px solid var(--glass-border);
  }

  .sidebar-header {
    height: 46px;
    padding: 0 12px 0 16px;
  }

  .mobile-close-btn {
    display: inline-flex;
  }

  .settings-main .modal-header {
    display: none;
  }

  .settings-nav {
    flex-direction: row;
    align-items: center;
    gap: 6px;
    padding: 0 12px 10px;
    overflow-x: auto;
    overflow-y: hidden;
    scrollbar-width: none;
    -webkit-overflow-scrolling: touch;
  }

  .settings-nav::-webkit-scrollbar {
    display: none;
  }

  .nav-item {
    width: auto;
    height: 32px;
    padding: 0 12px;
    border-radius: var(--radius-pill);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .modal-scroll {
    padding: 14px calc(14px + var(--safe-right)) calc(24px + var(--safe-bottom))
      calc(14px + var(--safe-left));
  }

  .modal-scroll :deep(.section) {
    padding: 14px;
  }

  .modal-scroll :deep(.field-grid-2) {
    grid-template-columns: 1fr;
  }

  .modal-scroll :deep(.setting-row:not(.is-clickable)),
  .modal-scroll :deep(.section-head-row),
  .modal-scroll :deep(.backup-actions),
  .modal-scroll :deep(.path-picker-row),
  .modal-scroll :deep(.bridge-footer-controls),
  .modal-scroll :deep(.boss-row),
  .modal-scroll :deep(.info-row) {
    flex-wrap: wrap;
  }

  .modal-scroll :deep(.setting-row.is-clickable) {
    flex-wrap: nowrap;
    align-items: center;
  }

  .modal-scroll :deep(.setting-row.is-clickable .setting-label) {
    flex: 1;
    min-width: 0;
    line-height: 1.45;
  }

  .modal-scroll :deep(.seg-group) {
    max-width: 100%;
    overflow-x: auto;
    scrollbar-width: none;
  }

  .modal-scroll :deep(.seg-btn) {
    white-space: nowrap;
    flex-shrink: 0;
  }

  .modal-scroll :deep(.text-input),
  .modal-scroll :deep(.shortcut-input) {
    height: 38px;
    font-size: 16px;
  }

  .modal-scroll :deep(.prompt-textarea) {
    font-size: 16px;
  }
}
</style>
