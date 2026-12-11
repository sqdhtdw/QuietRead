<script setup lang="ts">
import { computed, onBeforeUnmount, watch } from "vue";
import { RotateCcw } from "lucide-vue-next";
import DrawerShell from "@/components/layout/DrawerShell.vue";
import { settingsStore } from "@/stores/settings";
import type { AppSettingsPatch, DayThemeId, ReadingMode, ThemeId, ZhConvertMode } from "@/types";

const props = defineProps<{
  open: boolean;
}>();

const emit = defineEmits<{
  close: [];
  zhChange: [];
}>();

const s = settingsStore.state;

const THEMES: { id: ThemeId; label: string; bg: string; fg: string; border: string }[] = [
  { id: "paper", label: "素白", bg: "#faf9f6", fg: "#262626", border: "#ddd8ce" },
  { id: "sepia", label: "羊皮", bg: "#f4ecd8", fg: "#3a3124", border: "#d6c8a8" },
  { id: "sage", label: "护眼", bg: "#e7efe6", fg: "#283329", border: "#c3d2c2" },
  { id: "ink", label: "墨夜", bg: "#1c1d1f", fg: "#c9cdd1", border: "#373a40" },
];

const DAY_THEMES: { value: DayThemeId; label: string }[] = [
  { value: "paper", label: "素白" },
  { value: "sepia", label: "羊皮" },
  { value: "sage", label: "护眼" },
];

const effectiveTheme = settingsStore.effectiveTheme;

const READING_MODES: { value: ReadingMode; label: string }[] = [
  { value: "scroll", label: "上下滚动" },
  { value: "paginated-single", label: "单栏翻页" },
  { value: "paginated-dual", label: "双栏翻页" },
];

const ZH_MODES: { value: ZhConvertMode; label: string }[] = [
  { value: "none", label: "原文" },
  { value: "t2s", label: "转简体" },
  { value: "s2t", label: "转繁体" },
];

const recommendedFonts = computed(() => s.fonts.filter((f) => f.recommended));
const otherFonts = computed(() => s.fonts.filter((f) => !f.recommended));

let pendingReaderPatch: AppSettingsPatch = {};
let opacityTimer: number | null = null;
let pendingOpacity: number | null = null;

function readRangeNumber(event: Event): number {
  return Number((event.target as HTMLInputElement).value);
}

function previewReaderPatch(changes: AppSettingsPatch) {
  Object.assign(pendingReaderPatch, changes);
  settingsStore.preview(changes);
}

function commitReaderPatch(changes?: AppSettingsPatch) {
  if (changes) {
    Object.assign(pendingReaderPatch, changes);
  }
  if (Object.keys(pendingReaderPatch).length === 0) return;
  const toSave = pendingReaderPatch;
  pendingReaderPatch = {};
  void settingsStore.patch(toSave);
}

function previewOpacity(value: number) {
  pendingOpacity = value;
  settingsStore.preview({ windowOpacity: value });
  if (opacityTimer !== null) {
    window.clearTimeout(opacityTimer);
  }
  opacityTimer = window.setTimeout(() => {
    opacityTimer = null;
    if (pendingOpacity !== null) {
      const next = pendingOpacity;
      pendingOpacity = null;
      void settingsStore.applyOpacity(next);
    }
  }, 150);
}

function commitOpacity(value?: number) {
  if (opacityTimer !== null) {
    window.clearTimeout(opacityTimer);
    opacityTimer = null;
  }
  const target = value ?? pendingOpacity;
  pendingOpacity = null;
  if (target !== null) {
    void settingsStore.applyOpacity(target);
  }
}

function flushSliders() {
  commitReaderPatch();
  commitOpacity();
}

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      void settingsStore.ensureFontsLoaded();
    } else {
      flushSliders();
    }
  },
);

onBeforeUnmount(() => {
  flushSliders();
});

async function setZhMode(mode: ZhConvertMode) {
  if (s.data.zhConvert === mode) return;
  await settingsStore.patch({ zhConvert: mode });
  emit("zhChange");
}

async function handleReset() {
  pendingReaderPatch = {};
  const prevZh = s.data.zhConvert;
  await settingsStore.resetReader();
  if (prevZh !== settingsStore.state.data.zhConvert) {
    emit("zhChange");
  }
}
</script>

<template>
  <DrawerShell :open="open" title="排版与主题" side="right" :width="316" @close="emit('close')">
    <template #header-extra>
      <button
        type="button"
        class="icon-btn"
        title="恢复默认排版"
        aria-label="恢复默认排版"
        @click="handleReset"
      >
        <RotateCcw :size="14" :stroke-width="1.6" />
      </button>
    </template>

    <div class="panel-scroll">
      <section class="group">
        <div class="group-title">纸张主题</div>
        <div class="theme-grid">
          <button
            v-for="theme in THEMES"
            :key="theme.id"
            type="button"
            class="theme-swatch"
            :class="{ 'is-active': effectiveTheme === theme.id }"
            :style="{
              backgroundColor: theme.bg,
              color: theme.fg,
              borderColor: effectiveTheme === theme.id ? 'var(--accent)' : theme.border,
            }"
            @click="settingsStore.selectManualTheme(theme.id)"
          >
            {{ theme.label }}
          </button>
        </div>
        <label class="toggle-row">
          <span class="toggle-label">跟随系统深浅色</span>
          <input
            type="checkbox"
            class="toggle-check"
            :checked="s.data.followSystemTheme"
            @change="
              settingsStore.patch({ followSystemTheme: ($event.target as HTMLInputElement).checked })
            "
          />
        </label>
        <div v-if="s.data.followSystemTheme" class="sub-group">
          <span class="sub-label">日间偏好纸色</span>
          <div class="seg-group">
            <button
              v-for="item in DAY_THEMES"
              :key="item.value"
              type="button"
              class="seg-btn"
              :class="{ 'is-active': s.data.dayTheme === item.value }"
              @click="settingsStore.patch({ dayTheme: item.value })"
            >
              {{ item.label }}
            </button>
          </div>
        </div>
      </section>

      <section class="group">
        <div class="group-title">阅读模式</div>
        <div class="seg-group">
          <button
            v-for="mode in READING_MODES"
            :key="mode.value"
            type="button"
            class="seg-btn"
            :class="{ 'is-active': s.data.readingMode === mode.value }"
            @click="settingsStore.patch({ readingMode: mode.value })"
          >
            {{ mode.label }}
          </button>
        </div>
        <p v-if="s.data.readingMode === 'paginated-dual'" class="mode-hint">
          阅读区域窄于 860px 时自动平滑切为单栏
        </p>
      </section>

      <section class="group">
        <div class="group-title">正文字体</div>
        <select
          class="font-select"
          :value="s.data.fontFamily"
          aria-label="正文字体"
          @change="settingsStore.patch({ fontFamily: ($event.target as HTMLSelectElement).value })"
        >
          <option value="">默认书卷字体</option>
          <optgroup v-if="recommendedFonts.length > 0" label="推荐阅读字体">
            <option v-for="font in recommendedFonts" :key="font.family" :value="font.family">
              {{ font.family }}
            </option>
          </optgroup>
          <optgroup v-if="otherFonts.length > 0" label="系统字体">
            <option v-for="font in otherFonts" :key="font.family" :value="font.family">
              {{ font.family }}
            </option>
          </optgroup>
        </select>
      </section>

      <section class="group">
        <div class="range-head">
          <span class="group-title">字号</span>
          <span class="range-val">{{ s.data.fontSize }} px</span>
        </div>
        <input
          class="range-input"
          type="range"
          min="12"
          max="36"
          step="1"
          :value="s.data.fontSize"
          @input="previewReaderPatch({ fontSize: readRangeNumber($event) })"
          @change="commitReaderPatch({ fontSize: readRangeNumber($event) })"
        />
      </section>

      <section class="group">
        <div class="range-head">
          <span class="group-title">行高</span>
          <span class="range-val">{{ s.data.lineHeight.toFixed(2) }}</span>
        </div>
        <input
          class="range-input"
          type="range"
          min="1.2"
          max="2.6"
          step="0.05"
          :value="s.data.lineHeight"
          @input="previewReaderPatch({ lineHeight: readRangeNumber($event) })"
          @change="commitReaderPatch({ lineHeight: readRangeNumber($event) })"
        />
      </section>

      <section class="group">
        <div class="range-head">
          <span class="group-title">段落间距</span>
          <span class="range-val">{{ s.data.paragraphSpacing }} px</span>
        </div>
        <input
          class="range-input"
          type="range"
          min="0"
          max="36"
          step="2"
          :value="s.data.paragraphSpacing"
          @input="previewReaderPatch({ paragraphSpacing: readRangeNumber($event) })"
          @change="commitReaderPatch({ paragraphSpacing: readRangeNumber($event) })"
        />
      </section>

      <section class="group">
        <div class="range-head">
          <span class="group-title">首行缩进</span>
          <span class="range-val">{{ s.data.firstLineIndent }} em</span>
        </div>
        <input
          class="range-input"
          type="range"
          min="0"
          max="4"
          step="1"
          :value="s.data.firstLineIndent"
          @input="previewReaderPatch({ firstLineIndent: readRangeNumber($event) })"
          @change="commitReaderPatch({ firstLineIndent: readRangeNumber($event) })"
        />
      </section>

      <section class="group">
        <div class="range-head">
          <span class="group-title">正文栏宽</span>
          <span class="range-val">{{ s.data.contentWidth }} px</span>
        </div>
        <input
          class="range-input"
          type="range"
          min="480"
          max="1120"
          step="20"
          :value="s.data.contentWidth"
          @input="previewReaderPatch({ contentWidth: readRangeNumber($event) })"
          @change="commitReaderPatch({ contentWidth: readRangeNumber($event) })"
        />
      </section>

      <section class="group">
        <div class="group-title">繁简转换</div>
        <div class="seg-group">
          <button
            v-for="mode in ZH_MODES"
            :key="mode.value"
            type="button"
            class="seg-btn"
            :class="{ 'is-active': s.data.zhConvert === mode.value }"
            @click="setZhMode(mode.value)"
          >
            {{ mode.label }}
          </button>
        </div>
      </section>

      <section class="group">
        <div class="range-head">
          <span class="group-title">窗口不透明度</span>
          <span class="range-val">{{ Math.round(s.data.windowOpacity * 100) }}%</span>
        </div>
        <input
          class="range-input"
          type="range"
          min="0.35"
          max="1"
          step="0.05"
          :value="s.data.windowOpacity"
          @input="previewOpacity(readRangeNumber($event))"
          @change="commitOpacity(readRangeNumber($event))"
        />
      </section>
    </div>
  </DrawerShell>
</template>

<style scoped>
.panel-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 18px;
}

.group {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.group-title {
  font-size: 12px;
  color: var(--text-secondary);
}

.mode-hint {
  margin: 0;
  font-size: 11px;
  color: var(--text-muted);
}

.toggle-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding-top: 4px;
  cursor: pointer;
}

.toggle-label {
  font-size: 12px;
  color: var(--text-secondary);
}

.toggle-check {
  accent-color: var(--accent);
  cursor: pointer;
}

.sub-group {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.sub-label {
  font-size: 11.5px;
  color: var(--text-muted);
}

.range-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.range-val {
  font-size: 11.5px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.theme-grid {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 8px;
}

.theme-swatch {
  height: 36px;
  border-radius: var(--radius-sm);
  border: 1px solid transparent;
  font-size: 12.5px;
}

.theme-swatch.is-active {
  border-width: 2px;
  font-weight: 500;
}

.font-select {
  width: 100%;
  height: 32px;
  padding: 0 10px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-size: 12.5px;
}

.range-input {
  width: 100%;
  accent-color: var(--accent);
  cursor: pointer;
}

.seg-group {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  overflow: hidden;
}

.seg-btn {
  height: 30px;
  font-size: 12.5px;
  color: var(--text-secondary);
  background-color: var(--bg-page);
}

.seg-btn + .seg-btn {
  border-left: 1px solid var(--border-subtle);
}

.seg-btn.is-active {
  background-color: var(--bg-active);
  color: var(--text-primary);
  font-weight: 500;
}
</style>
