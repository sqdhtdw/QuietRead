<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { Copy, Filter, MessageSquareText, Search, Trash2, X } from "lucide-vue-next";
import type { BookHighlight, HighlightColor, PurifyScope } from "@/types";
import { HIGHLIGHT_COLOR_OPTIONS, type SelectionAnchor } from "@/utils/highlights";

const VIEWPORT_MARGIN = 12;
const TOP_SAFE_OFFSET = 46;
const GAP = 10;

const props = defineProps<{
  selection: SelectionAnchor | null;
  activeHighlight: BookHighlight | null;
  highlightRect: DOMRect | null;
  purifying?: boolean;
}>();

const emit = defineEmits<{
  highlight: [color: HighlightColor];
  purify: [scope: PurifyScope];
  search: [keyword: string];
  askAi: [quote: string];
  copy: [text: string];
  updateHighlight: [highlightId: string, patch: { color?: HighlightColor; note?: string }];
  deleteHighlight: [highlightId: string];
  close: [];
  panelModeChange: [sticky: boolean];
}>();

const panelRef = ref<HTMLElement | null>(null);
const noteInputRef = ref<HTMLTextAreaElement | null>(null);
const purifyConfirming = ref(false);
const purifyScope = ref<PurifyScope>("book");
const noteDraft = ref("");
const coords = ref({ left: 0, top: 0, ready: false });

const isOpen = computed(() => Boolean(props.activeHighlight && props.highlightRect) || Boolean(props.selection));
const targetRect = computed<DOMRect | null>(() =>
  props.activeHighlight ? props.highlightRect : (props.selection?.rect ?? null),
);
const purifyPreview = computed(() => {
  const raw = props.selection?.displayText ?? "";
  return raw.length > 80 ? `${raw.slice(0, 80)}…` : raw;
});

function updatePosition() {
  const rect = targetRect.value;
  const el = panelRef.value;
  if (!rect || !el) {
    coords.value.ready = false;
    return;
  }
  const panelW = el.offsetWidth;
  const panelH = el.offsetHeight;
  const vw = window.innerWidth;
  const vh = window.innerHeight;

  const idealLeft = rect.left + rect.width / 2 - panelW / 2;
  const left = Math.round(Math.min(Math.max(VIEWPORT_MARGIN, idealLeft), Math.max(VIEWPORT_MARGIN, vw - panelW - VIEWPORT_MARGIN)));

  let top = rect.top - panelH - GAP;
  if (top < TOP_SAFE_OFFSET) {
    top = rect.bottom + GAP;
  }
  top = Math.round(Math.min(Math.max(TOP_SAFE_OFFSET, top), Math.max(TOP_SAFE_OFFSET, vh - panelH - VIEWPORT_MARGIN)));

  coords.value = { left, top, ready: true };
}

watch(
  () => [props.selection, props.activeHighlight?.id, props.highlightRect, purifyConfirming.value] as const,
  async () => {
    if (!props.selection) {
      purifyConfirming.value = false;
    }
    emit("panelModeChange", Boolean(props.activeHighlight) || purifyConfirming.value);
    if (!isOpen.value) {
      coords.value.ready = false;
      return;
    }
    await nextTick();
    updatePosition();
  },
  { immediate: true },
);

watch(
  () => props.activeHighlight,
  (hl) => {
    noteDraft.value = hl?.note ?? "";
  },
  { immediate: true },
);

function openPurifyConfirm() {
  purifyScope.value = "book";
  purifyConfirming.value = true;
}

function handleSaveNote() {
  if (!props.activeHighlight) return;
  const next = noteDraft.value.trim();
  if (next !== props.activeHighlight.note) {
    emit("updateHighlight", props.activeHighlight.id, { note: next });
  }
  emit("close");
}

function handleChangeColor(color: HighlightColor) {
  if (!props.activeHighlight || props.activeHighlight.color === color) return;
  emit("updateHighlight", props.activeHighlight.id, { color });
}
</script>

<template>
  <Teleport to="body">
    <div
      v-if="isOpen"
      ref="panelRef"
      class="sel-popover"
      :class="{ 'is-card': Boolean(activeHighlight) || purifyConfirming, 'is-ready': coords.ready }"
      :style="{ left: `${coords.left}px`, top: `${coords.top}px` }"
      data-reader-overlay
      role="dialog"
      aria-label="划词操作"
      @click.stop
    >
      <!-- 已有高亮批注编辑态 -->
      <div v-if="activeHighlight" class="pop-card">
        <div class="pop-head">
          <div class="swatch-row">
            <button
              v-for="opt in HIGHLIGHT_COLOR_OPTIONS"
              :key="opt.value"
              type="button"
              class="swatch-btn"
              :class="{ 'is-active': activeHighlight.color === opt.value }"
              :title="`切换为${opt.label}`"
              :aria-label="`切换为${opt.label}`"
              @click="handleChangeColor(opt.value)"
            >
              <span
                class="swatch-dot"
                :style="{ backgroundColor: opt.bgVar, borderColor: opt.lineVar }"
              />
            </button>
          </div>
          <div class="pop-head-actions">
            <button
              type="button"
              class="pop-icon-btn is-danger"
              title="删除标注"
              aria-label="删除标注"
              @click="emit('deleteHighlight', activeHighlight.id)"
            >
              <Trash2 :size="13.5" :stroke-width="1.6" />
            </button>
            <button
              type="button"
              class="pop-icon-btn"
              title="关闭"
              aria-label="关闭"
              @click="emit('close')"
            >
              <X :size="13.5" :stroke-width="1.6" />
            </button>
          </div>
        </div>

        <textarea
          ref="noteInputRef"
          v-model="noteDraft"
          class="note-input"
          rows="2"
          maxlength="500"
          placeholder="写一点批注（Ctrl+Enter 保存，Esc 关闭）"
          @keydown.stop
          @keydown.esc.prevent.stop="emit('close')"
          @keydown.ctrl.enter.prevent.stop="handleSaveNote"
          @keydown.meta.enter.prevent.stop="handleSaveNote"
        />

        <div class="pop-foot">
          <span class="char-count">{{ noteDraft.length }}/500</span>
          <button type="button" class="btn pop-btn" @click="emit('close')">取消</button>
          <button type="button" class="btn btn-primary pop-btn" @click="handleSaveNote">保存</button>
        </div>
      </div>

      <!-- 一键净化行内确认态 -->
      <div v-else-if="selection && purifyConfirming" class="pop-card">
        <div class="pop-head">
          <span class="pop-title">一键净化选中文本</span>
          <button
            type="button"
            class="pop-icon-btn"
            title="返回"
            aria-label="返回"
            :disabled="purifying"
            @mousedown.prevent
            @click="purifyConfirming = false"
          >
            <X :size="13.5" :stroke-width="1.6" />
          </button>
        </div>

        <p class="purify-preview">{{ purifyPreview }}</p>

        <div class="scope-seg">
          <button
            type="button"
            class="scope-btn"
            :class="{ 'is-active': purifyScope === 'book' }"
            :disabled="purifying"
            @mousedown.prevent
            @click="purifyScope = 'book'"
          >
            仅当前书籍
          </button>
          <button
            type="button"
            class="scope-btn"
            :class="{ 'is-active': purifyScope === 'global' }"
            :disabled="purifying"
            @mousedown.prevent
            @click="purifyScope = 'global'"
          >
            全局生效
          </button>
        </div>

        <div class="pop-foot">
          <span class="scope-hint">按字面文本转义后清除</span>
          <button
            type="button"
            class="btn pop-btn"
            :disabled="purifying"
            @mousedown.prevent
            @click="purifyConfirming = false"
          >
            取消
          </button>
          <button
            type="button"
            class="btn btn-primary pop-btn"
            :disabled="purifying"
            @mousedown.prevent
            @click="emit('purify', purifyScope)"
          >
            {{ purifying ? "处理中…" : "确认净化" }}
          </button>
        </div>
      </div>

      <!-- 默认划词工具条 -->
      <div v-else-if="selection" class="pop-bar">
        <div class="swatch-row">
          <button
            v-for="opt in HIGHLIGHT_COLOR_OPTIONS"
            :key="opt.value"
            type="button"
            class="swatch-btn"
            :title="`高亮：${opt.label}`"
            :aria-label="`使用${opt.label}高亮`"
            @mousedown.prevent
            @click="emit('highlight', opt.value)"
          >
            <span
              class="swatch-dot"
              :style="{ backgroundColor: opt.bgVar, borderColor: opt.lineVar }"
            />
          </button>
        </div>

        <span class="bar-sep" aria-hidden="true" />

        <button
          type="button"
          class="bar-action"
          title="向 AI 小助手提问选中片段"
          @mousedown.prevent
          @click="emit('askAi', selection.displayText)"
        >
          <MessageSquareText :size="13" :stroke-width="1.6" />
          <span>问 AI</span>
        </button>
        <button
          type="button"
          class="bar-action"
          title="添加为广告净化规则"
          @mousedown.prevent
          @click="openPurifyConfirm"
        >
          <Filter :size="13" :stroke-width="1.6" />
          <span>净化</span>
        </button>
        <button
          type="button"
          class="bar-action"
          title="在本书中搜索"
          @mousedown.prevent
          @click="emit('search', selection.displayText)"
        >
          <Search :size="13" :stroke-width="1.6" />
          <span>搜索</span>
        </button>
        <button
          type="button"
          class="bar-action"
          title="复制选中文本"
          @mousedown.prevent
          @click="emit('copy', selection.displayText)"
        >
          <Copy :size="13" :stroke-width="1.6" />
          <span>复制</span>
        </button>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.sel-popover {
  position: fixed;
  z-index: var(--z-popover);
  background-color: var(--glass-bg-reader);
  backdrop-filter: var(--glass-filter);
  -webkit-backdrop-filter: var(--glass-filter);
  border: 1px solid var(--glass-border);
  border-radius: var(--radius-pill);
  box-shadow: var(--shadow-float), var(--glass-inner-border);
  overflow: hidden;
  color: var(--text-primary);
  font-family: var(--font-ui);
  opacity: 0;
  pointer-events: auto;
  user-select: none;
  transition: opacity 140ms ease;
}

.sel-popover.is-card {
  border-radius: var(--radius-md);
}

.sel-popover.is-ready {
  opacity: 1;
}

.pop-bar {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  height: 38px;
  padding: 0 8px;
  white-space: nowrap;
}

.swatch-row {
  display: inline-flex;
  align-items: center;
  gap: 3px;
}

.swatch-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 26px;
  height: 26px;
  border-radius: var(--radius-pill);
  transition: background-color var(--transition-fast), transform var(--transition-fast);
}

.swatch-btn:hover {
  background-color: var(--bg-hover);
  transform: scale(1.08);
}

.swatch-dot {
  width: 14px;
  height: 14px;
  border-radius: 50%;
  border: 1.5px solid transparent;
  display: block;
}

.swatch-btn.is-active .swatch-dot {
  width: 16px;
  height: 16px;
  border-width: 2px;
}

.bar-sep {
  width: 1px;
  height: 15px;
  margin: 0 4px;
  background-color: var(--border-subtle);
}

.bar-action {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 28px;
  padding: 0 9px;
  border-radius: var(--radius-pill);
  font-size: 12px;
  font-weight: 500;
  color: var(--text-primary);
  transition: background-color var(--transition-fast), color var(--transition-fast);
}

.bar-action:hover {
  background-color: var(--bg-hover);
  color: var(--accent);
}

.pop-card {
  width: 296px;
  padding: 12px 14px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.pop-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.pop-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
}

.pop-head-actions {
  display: inline-flex;
  align-items: center;
  gap: 2px;
}

.pop-icon-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 26px;
  height: 26px;
  border-radius: var(--radius-pill);
  color: var(--text-secondary);
  transition: background-color var(--transition-fast), color var(--transition-fast);
}

.pop-icon-btn:hover:not(:disabled) {
  background-color: var(--bg-hover);
  color: var(--text-primary);
}

.pop-icon-btn.is-danger:hover:not(:disabled) {
  color: var(--danger);
}

.purify-preview {
  margin: 0;
  padding: 8px 10px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-secondary);
  word-break: break-word;
  max-height: 54px;
  overflow: hidden;
  user-select: text;
}

.scope-seg {
  display: grid;
  grid-template-columns: repeat(2, 1fr);
  gap: 2px;
  padding: 2px;
  border-radius: var(--radius-pill);
  background-color: var(--bg-surface);
}

.scope-btn {
  height: 26px;
  border-radius: var(--radius-pill);
  font-size: 12px;
  color: var(--text-secondary);
  background-color: transparent;
  transition: background-color var(--transition-fast), color var(--transition-fast),
    box-shadow var(--transition-fast);
}

.scope-btn.is-active {
  background-color: var(--bg-elevated);
  color: var(--text-primary);
  font-weight: 600;
  box-shadow: var(--shadow-segment);
}

.note-input {
  width: 100%;
  min-height: 62px;
  padding: 8px 10px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-size: 12.5px;
  line-height: 1.5;
  resize: vertical;
  user-select: text;
}

.pop-foot {
  display: flex;
  align-items: center;
  gap: 6px;
}

.char-count,
.scope-hint {
  margin-right: auto;
  font-size: 11px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.pop-btn {
  height: 28px;
  padding: 0 12px;
  border-radius: var(--radius-pill);
  font-size: 12px;
}
</style>
