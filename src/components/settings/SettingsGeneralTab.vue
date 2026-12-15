<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from "vue";
import { confirm } from "@tauri-apps/plugin-dialog";
import { RotateCcw } from "lucide-vue-next";
import { formatApiError } from "@/api/client";
import { setBossKey } from "@/api/system";
import { settingsStore } from "@/stores/settings";
import { toastStore } from "@/stores/toast";
import {
  ApiError,
  type CloseBehavior,
  type DayThemeId,
  type PageTurnMode,
  type ReadingMode,
} from "@/types";

const BOSS_KEY_PRESETS = ["Alt+Q", "Ctrl+Shift+H"] as const;
const DAY_THEMES: { value: DayThemeId; label: string }[] = [
  { value: "paper", label: "素白" },
  { value: "sepia", label: "羊皮" },
  { value: "sage", label: "护眼" },
];
const PAGE_TURN_MODES: { value: PageTurnMode; label: string }[] = [
  { value: "scroll", label: "上下滚动" },
  { value: "slide", label: "左右平移" },
  { value: "curl", label: "左右仿真" },
];
const PAGINATED_COLUMNS: { value: Exclude<ReadingMode, "scroll">; label: string }[] = [
  { value: "paginated-single", label: "单栏" },
  { value: "paginated-dual", label: "双栏" },
];

const emit = defineEmits<{
  recordingChange: [recording: boolean];
}>();

const s = settingsStore.state;

const bossEnabled = ref(s.data.bossKeyEnabled);
const bossShortcut = ref(s.data.bossKeyShortcut || "Alt+Q");
const recordingKey = ref(false);
const bossSaving = ref(false);
const bossError = ref<string | null>(null);
const resetting = ref(false);

let opacityTimer: number | null = null;
let pendingOpacity: number | null = null;

watch(recordingKey, (val) => {
  emit("recordingChange", val);
});

watch(
  () => [s.data.bossKeyEnabled, s.data.bossKeyShortcut] as const,
  ([enabled, shortcut]) => {
    bossEnabled.value = enabled;
    bossShortcut.value = shortcut || "Alt+Q";
  },
);

function flushOpacity(explicit?: number) {
  if (opacityTimer !== null) {
    window.clearTimeout(opacityTimer);
    opacityTimer = null;
  }
  const target = explicit ?? pendingOpacity;
  pendingOpacity = null;
  if (target !== null) {
    void settingsStore.applyOpacity(target);
  }
}

function handleOpacityInput(event: Event) {
  const val = Number((event.target as HTMLInputElement).value);
  pendingOpacity = val;
  settingsStore.preview({ windowOpacity: val });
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

function setCloseBehavior(value: CloseBehavior) {
  if (s.data.closeBehavior === value) return;
  void settingsStore.patch({ closeBehavior: value });
}

function setPageTurnMode(value: PageTurnMode) {
  if (s.data.pageTurnMode === value) return;
  void settingsStore.setPageTurnMode(value);
}

function setReadingMode(value: ReadingMode) {
  if (s.data.readingMode === value) return;
  void settingsStore.patch({ readingMode: value });
}

function mapEventMainKey(event: KeyboardEvent): string | null {
  const code = event.code;
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^F([1-9]|1[0-2])$/.test(code)) return code;
  if (code === "Space") return "Space";
  if (code === "Backquote") return "Backquote";
  if (code === "Minus") return "Minus";
  if (code === "Equal") return "Equal";
  if (code === "BracketLeft") return "BracketLeft";
  if (code === "BracketRight") return "BracketRight";
  if (code === "Slash") return "Slash";
  return null;
}

function handleShortcutKeyDown(event: KeyboardEvent) {
  event.preventDefault();
  event.stopPropagation();

  if (event.key === "Escape") {
    recordingKey.value = false;
    (event.target as HTMLInputElement).blur();
    return;
  }
  if (event.key === "Backspace" || event.key === "Delete") {
    bossShortcut.value = "";
    bossError.value = null;
    return;
  }
  if (["Control", "Alt", "Shift", "Meta"].includes(event.key)) {
    return;
  }

  const mods: string[] = [];
  if (event.ctrlKey) mods.push("Ctrl");
  if (event.altKey) mods.push("Alt");
  if (event.shiftKey) mods.push("Shift");
  if (mods.length === 0) {
    bossError.value = "请至少搭配 Ctrl、Alt 或 Shift 修饰键";
    return;
  }

  const mainKey = mapEventMainKey(event);
  if (!mainKey) {
    bossError.value = "暂不支持该按键，请使用字母、数字或 F1～F12";
    return;
  }

  bossShortcut.value = `${mods.join("+")}+${mainKey}`;
  bossError.value = null;
}

async function applyBossKey(enabled: boolean, shortcut: string) {
  bossSaving.value = true;
  bossError.value = null;
  try {
    await setBossKey(enabled, shortcut);
    await settingsStore.load();
    bossEnabled.value = s.data.bossKeyEnabled;
    bossShortcut.value = s.data.bossKeyShortcut || "Alt+Q";
    toastStore.success(enabled ? `老板键已设为 ${s.data.bossKeyShortcut}` : "已关闭全局老板键");
  } catch (err) {
    if (err instanceof ApiError && err.code === "SHORTCUT_CONFLICT") {
      bossError.value = `热键「${shortcut}」已被系统或其他程序占用，请更换组合`;
    } else {
      bossError.value = formatApiError(err, "保存老板键失败");
    }
    bossEnabled.value = s.data.bossKeyEnabled;
  } finally {
    bossSaving.value = false;
  }
}

function handleToggleBossEnabled(event: Event) {
  const checked = (event.target as HTMLInputElement).checked;
  bossEnabled.value = checked;
  void applyBossKey(checked, bossShortcut.value.trim());
}

function pickPreset(preset: string) {
  bossShortcut.value = preset;
  bossError.value = null;
  if (bossEnabled.value) {
    void applyBossKey(true, preset);
  }
}

async function handleResetReaderSettings() {
  if (resetting.value) return;
  const ok = await confirm(
    "确定恢复默认阅读排版设置（主题、字体、字号、行距、栏宽与阅读模式）吗？书源、AI、WebDAV 与书架分组配置将被保留。",
    {
      title: "恢复默认阅读设置",
      kind: "warning",
      okLabel: "确认恢复",
      cancelLabel: "取消",
    },
  );
  if (!ok) return;
  resetting.value = true;
  try {
    await settingsStore.resetReader();
  } finally {
    resetting.value = false;
  }
}

onBeforeUnmount(() => {
  flushOpacity();
  if (recordingKey.value) {
    emit("recordingChange", false);
  }
});

defineExpose({
  flushDrafts: () => flushOpacity(),
});
</script>

<template>
  <div class="tab-panel">
    <section class="section">
      <h3 class="section-title">窗口与启动</h3>

      <div class="setting-row">
        <div class="setting-label">关闭按钮行为</div>
        <div class="seg-group">
          <button
            type="button"
            class="seg-btn"
            :class="{ 'is-active': s.data.closeBehavior === 'exit' }"
            @click="setCloseBehavior('exit')"
          >
            直接退出
          </button>
          <button
            type="button"
            class="seg-btn"
            :class="{ 'is-active': s.data.closeBehavior === 'tray' }"
            @click="setCloseBehavior('tray')"
          >
            最小化到托盘
          </button>
        </div>
      </div>

      <label class="setting-row is-clickable">
        <span class="setting-label">启动时自动恢复上次阅读书籍</span>
        <input
          type="checkbox"
          class="setting-check"
          :checked="s.data.autoRestoreLastBook"
          @change="
            settingsStore.patch({ autoRestoreLastBook: ($event.target as HTMLInputElement).checked })
          "
        />
      </label>

      <label class="setting-row is-clickable">
        <span class="setting-label">主题跟随系统深浅色</span>
        <input
          type="checkbox"
          class="setting-check"
          :checked="s.data.followSystemTheme"
          @change="
            settingsStore.patch({ followSystemTheme: ($event.target as HTMLInputElement).checked })
          "
        />
      </label>

      <div v-if="s.data.followSystemTheme" class="setting-row">
        <div class="setting-label">日间偏好纸色</div>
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

      <label class="setting-row is-clickable">
        <span class="setting-label">窗口置顶</span>
        <input
          type="checkbox"
          class="setting-check"
          :checked="s.data.alwaysOnTop"
          @change="settingsStore.patch({ alwaysOnTop: ($event.target as HTMLInputElement).checked })"
        />
      </label>

      <div class="setting-stack">
        <div class="setting-row">
          <span class="setting-label">主窗口不透明度</span>
          <span class="setting-value">{{ Math.round(s.data.windowOpacity * 100) }}%</span>
        </div>
        <input
          type="range"
          class="setting-range"
          min="0.35"
          max="1"
          step="0.05"
          :value="s.data.windowOpacity"
          @input="handleOpacityInput"
          @change="flushOpacity(Number(($event.target as HTMLInputElement).value))"
        />
      </div>
    </section>

    <section class="section">
      <h3 class="section-title">摸鱼小窗与阅读默认</h3>

      <div class="setting-row">
        <div class="setting-label">默认翻页模式</div>
        <div class="seg-group">
          <button
            v-for="item in PAGE_TURN_MODES"
            :key="item.value"
            type="button"
            class="seg-btn"
            :class="{ 'is-active': s.data.pageTurnMode === item.value }"
            @click="setPageTurnMode(item.value)"
          >
            {{ item.label }}
          </button>
        </div>
      </div>

      <div v-if="s.data.pageTurnMode !== 'scroll'" class="setting-row">
        <div class="setting-label">分页默认栏数</div>
        <div class="seg-group">
          <button
            v-for="item in PAGINATED_COLUMNS"
            :key="item.value"
            type="button"
            class="seg-btn"
            :class="{ 'is-active': s.data.readingMode === item.value }"
            @click="setReadingMode(item.value)"
          >
            {{ item.label }}
          </button>
        </div>
      </div>

      <label class="setting-row is-clickable">
        <span class="setting-label">进入摸鱼小窗时置顶显示（Alt+M）</span>
        <input
          type="checkbox"
          class="setting-check"
          :checked="s.data.miniWindowAlwaysOnTop"
          @change="
            settingsStore.patch({ miniWindowAlwaysOnTop: ($event.target as HTMLInputElement).checked })
          "
        />
      </label>

      <div class="setting-stack">
        <div class="setting-row">
          <span class="setting-label">摸鱼小窗不透明度</span>
          <span class="setting-value">{{ s.data.miniWindowOpacity }}%</span>
        </div>
        <input
          type="range"
          class="setting-range"
          min="30"
          max="100"
          step="5"
          :value="s.data.miniWindowOpacity"
          @input="
            settingsStore.preview({
              miniWindowOpacity: Number(($event.target as HTMLInputElement).value),
            })
          "
          @change="
            settingsStore.patch({
              miniWindowOpacity: Number(($event.target as HTMLInputElement).value),
            })
          "
        />
        <span class="section-desc">
          已记住小窗尺寸：{{ s.data.miniWindowWidth }} × {{ s.data.miniWindowHeight }} px（拖拽小窗边缘自动保存）
        </span>
      </div>

      <label class="setting-row is-clickable">
        <span class="setting-label">失焦且鼠标移出小窗时自动淡化</span>
        <input
          type="checkbox"
          class="setting-check"
          :checked="s.data.miniAutoFade"
          @change="
            settingsStore.patch({ miniAutoFade: ($event.target as HTMLInputElement).checked })
          "
        />
      </label>

      <div v-if="s.data.miniAutoFade" class="setting-stack">
        <div class="setting-row">
          <span class="setting-label">失焦淡化不透明度</span>
          <span class="setting-value">{{ Math.round(s.data.miniIdleOpacity * 100) }}%</span>
        </div>
        <input
          type="range"
          class="setting-range"
          min="0.15"
          max="0.6"
          step="0.05"
          :value="s.data.miniIdleOpacity"
          @input="
            settingsStore.preview({
              miniIdleOpacity: Number(($event.target as HTMLInputElement).value),
            })
          "
          @change="
            settingsStore.patch({
              miniIdleOpacity: Number(($event.target as HTMLInputElement).value),
            })
          "
        />
        <span class="section-desc">
          鼠标移回小窗或窗口重新聚焦时即刻恢复小窗正常透明度（无需点击抢焦点）。
        </span>
      </div>

      <label class="setting-row is-clickable">
        <span class="setting-label">小窗等宽代码伪装样式</span>
        <input
          type="checkbox"
          class="setting-check"
          :checked="s.data.miniStealthCodeMode"
          @change="
            settingsStore.patch({
              miniStealthCodeMode: ($event.target as HTMLInputElement).checked,
            })
          "
        />
      </label>

      <div class="setting-row reset-row">
        <span class="section-desc">将字体、字号、纸张主题与默认阅读模式恢复出厂值</span>
        <button
          type="button"
          class="btn check-update-btn"
          :disabled="resetting"
          @click="void handleResetReaderSettings()"
        >
          <RotateCcw :size="13" :stroke-width="1.6" />
          <span>恢复默认阅读设置</span>
        </button>
      </div>
    </section>

    <section class="section">
      <h3 class="section-title">全局老板键</h3>

      <label class="setting-row is-clickable">
        <span class="setting-label">启用快捷键快速隐藏 / 恢复窗口</span>
        <input
          type="checkbox"
          class="setting-check"
          :checked="bossEnabled"
          :disabled="bossSaving"
          @change="handleToggleBossEnabled"
        />
      </label>

      <div class="boss-row">
        <input
          type="text"
          class="shortcut-input"
          :class="{ 'is-recording': recordingKey }"
          :value="recordingKey ? '请按下组合键…' : bossShortcut"
          readonly
          aria-label="全局老板键快捷键"
          @focus="recordingKey = true"
          @blur="recordingKey = false"
          @keydown="handleShortcutKeyDown"
        />
        <button
          type="button"
          class="btn"
          :disabled="bossSaving || !bossShortcut.trim()"
          @click="applyBossKey(true, bossShortcut.trim())"
        >
          {{ bossSaving ? "保存中…" : "应用" }}
        </button>
      </div>

      <div class="preset-row">
        <span class="preset-label">预设：</span>
        <button
          v-for="preset in BOSS_KEY_PRESETS"
          :key="preset"
          type="button"
          class="preset-chip"
          :class="{ 'is-active': bossShortcut.toLowerCase() === preset.toLowerCase() }"
          @click="pickPreset(preset)"
        >
          {{ preset }}
        </button>
      </div>

      <p v-if="bossError" class="update-notice is-error">{{ bossError }}</p>
    </section>
  </div>
</template>

<style scoped>
.reset-row {
  margin-top: 2px;
  padding-top: 12px;
  border-top: 1px solid var(--border-subtle);
}
</style>
