<script setup lang="ts">
import { computed } from "vue";
import { Pause, Play, Settings, SkipBack, SkipForward, Square, Timer } from "lucide-vue-next";
import type { EdgeVoiceInfo } from "@/api/tts";
import {
  TTS_ENGINE_OPTIONS,
  TTS_RATES,
  TTS_SLEEP_OPTIONS,
  type TtsSleepMode,
  type TtsVoiceOption,
} from "@/composables/useTts";
import type { TtsEngineId } from "@/types";

const props = defineProps<{
  visible: boolean;
  isPlaying: boolean;
  engine: TtsEngineId;
  edgeVoice: string;
  edgeVoices: EdgeVoiceInfo[];
  customVoiceLabel: string;
  fallbackToLocal: boolean;
  rate: number;
  voiceURI: string;
  voices: TtsVoiceOption[];
  currentIndex: number;
  totalSegments: number;
  sleepMode: TtsSleepMode;
  sleepRemainingSec: number;
}>();

const emit = defineEmits<{
  togglePlay: [];
  prev: [];
  next: [];
  changeEngine: [engine: TtsEngineId];
  changeEdgeVoice: [voiceId: string];
  changeRate: [rate: number];
  changeVoice: [voiceURI: string];
  changeSleep: [mode: TtsSleepMode];
  openSettings: [];
  stop: [];
}>();

function formatCountdown(totalSec: number): string {
  const safe = Math.max(0, Math.floor(totalSec));
  const mins = Math.floor(safe / 60);
  const secs = safe % 60;
  return `${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
}

const sleepBadge = computed(() => {
  if (props.sleepMode === "off") return "";
  if (props.sleepMode === "chapter") return "本章后停";
  return formatCountdown(props.sleepRemainingSec);
});

const chineseVoices = computed(() => props.voices.filter((v) => v.isChinese));
const otherVoices = computed(() => props.voices.filter((v) => !v.isChinese));
const segmentLabel = computed(() =>
  props.totalSegments > 0 ? `${props.currentIndex + 1}/${props.totalSegments}` : "0/0",
);
</script>

<template>
  <Transition name="tts-bar">
    <div
      v-if="visible"
      class="tts-bar"
      data-reader-overlay
      role="region"
      aria-label="听书控制栏"
      @click.stop
    >
      <div class="tts-controls">
        <button
          type="button"
          class="icon-btn tts-btn"
          title="上一段"
          aria-label="上一段"
          :disabled="currentIndex <= 0"
          @click="emit('prev')"
        >
          <SkipBack :size="14" :stroke-width="1.6" />
        </button>
        <button
          type="button"
          class="icon-btn tts-play-btn"
          :title="isPlaying ? '暂停朗读' : '继续朗读'"
          :aria-label="isPlaying ? '暂停朗读' : '继续朗读'"
          @click="emit('togglePlay')"
        >
          <Pause v-if="isPlaying" :size="14" :stroke-width="1.8" />
          <Play v-else :size="14" :stroke-width="1.8" />
        </button>
        <button
          type="button"
          class="icon-btn tts-btn"
          title="下一段"
          aria-label="下一段"
          @click="emit('next')"
        >
          <SkipForward :size="14" :stroke-width="1.6" />
        </button>
      </div>

      <span class="tts-divider" aria-hidden="true" />

      <select
        class="tts-select tts-rate"
        :value="rate"
        title="朗读语速"
        aria-label="朗读语速"
        @change="emit('changeRate', Number(($event.target as HTMLSelectElement).value))"
      >
        <option v-for="r in TTS_RATES" :key="r" :value="r">{{ r.toFixed(1) }}x</option>
      </select>

      <select
        class="tts-select tts-engine"
        :value="engine"
        title="听书引擎"
        aria-label="听书引擎"
        @change="emit('changeEngine', ($event.target as HTMLSelectElement).value as TtsEngineId)"
      >
        <option v-for="opt in TTS_ENGINE_OPTIONS" :key="opt.value" :value="opt.value">
          {{ opt.label }}
        </option>
      </select>

      <select
        v-if="engine === 'local' || fallbackToLocal"
        class="tts-select tts-voice"
        :value="voiceURI"
        title="系统语音包"
        aria-label="系统语音包"
        @change="emit('changeVoice', ($event.target as HTMLSelectElement).value)"
      >
        <option v-if="voices.length === 0" value="">无可用语音</option>
        <optgroup v-if="chineseVoices.length > 0" label="中文 / 多语语音">
          <option v-for="v in chineseVoices" :key="v.voiceURI" :value="v.voiceURI">
            {{ v.name }}
          </option>
        </optgroup>
        <optgroup v-if="otherVoices.length > 0" label="其他语音">
          <option v-for="v in otherVoices" :key="v.voiceURI" :value="v.voiceURI">
            {{ v.name }} ({{ v.lang }})
          </option>
        </optgroup>
      </select>

      <select
        v-else-if="engine === 'edge'"
        class="tts-select tts-voice"
        :value="edgeVoice"
        title="微软在线音色"
        aria-label="微软在线音色"
        @change="emit('changeEdgeVoice', ($event.target as HTMLSelectElement).value)"
      >
        <option v-for="v in edgeVoices" :key="v.id" :value="v.id">
          {{ v.label }}
        </option>
      </select>

      <button
        v-else
        type="button"
        class="tts-custom-chip text-ellipsis"
        :title="`自定义接口：${customVoiceLabel}（点击前往听书设置）`"
        @click="emit('openSettings')"
      >
        {{ customVoiceLabel }}
      </button>

      <span v-if="fallbackToLocal" class="tts-fallback-badge" title="网络语音不可用，已自动切换为本地离线语音">
        已降级本地
      </span>

      <div class="tts-sleep">
        <Timer :size="13" :stroke-width="1.6" class="tts-sleep-icon" />
        <select
          class="tts-select tts-sleep-select"
          :value="sleepMode"
          title="睡眠定时"
          aria-label="听书睡眠定时"
          @change="emit('changeSleep', ($event.target as HTMLSelectElement).value as TtsSleepMode)"
        >
          <option v-for="opt in TTS_SLEEP_OPTIONS" :key="opt.value" :value="opt.value">
            {{ opt.label }}
          </option>
        </select>
        <span v-if="sleepBadge" class="tts-sleep-badge">{{ sleepBadge }}</span>
      </div>

      <span class="tts-progress">{{ segmentLabel }}</span>

      <button
        type="button"
        class="icon-btn tts-btn"
        title="听书语音设置"
        aria-label="听书语音设置"
        @click="emit('openSettings')"
      >
        <Settings :size="13" :stroke-width="1.6" />
      </button>

      <button
        type="button"
        class="icon-btn tts-btn"
        title="停止听书"
        aria-label="停止听书"
        @click="emit('stop')"
      >
        <Square :size="12" :stroke-width="1.7" />
      </button>
    </div>
  </Transition>
</template>

<style scoped>
.tts-bar {
  position: absolute;
  left: 50%;
  bottom: calc(44px + var(--safe-bottom));
  transform: translateX(-50%);
  z-index: var(--z-reader-chrome);
  display: inline-flex;
  align-items: center;
  gap: 8px;
  max-width: calc(100% - 32px - var(--safe-left) - var(--safe-right));
  height: 44px;
  padding: 0 12px;
  border-radius: var(--radius-pill);
  border: 1px solid var(--glass-border);
  background-color: var(--glass-bg-reader);
  backdrop-filter: var(--glass-filter);
  -webkit-backdrop-filter: var(--glass-filter);
  box-shadow: var(--shadow-float), var(--glass-inner-border);
  overflow: hidden;
  will-change: transform, opacity;
}

.tts-controls {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}

.tts-btn {
  width: 28px;
  height: 28px;
  border-radius: var(--radius-pill);
}

.tts-play-btn {
  width: 30px;
  height: 30px;
  border-radius: var(--radius-pill);
  background-color: var(--accent);
  color: var(--accent-contrast);
  box-shadow: 0 2px 6px rgba(0, 122, 255, 0.28);
}

.tts-play-btn:hover {
  background-color: var(--accent-hover);
  color: var(--accent-contrast);
}

.tts-divider {
  width: 1px;
  height: 16px;
  background-color: var(--border-subtle);
}

.tts-select {
  height: 28px;
  padding: 0 8px;
  border-radius: var(--radius-pill);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-elevated);
  color: var(--text-primary);
  font-size: 12px;
  cursor: pointer;
}

.tts-rate {
  width: 64px;
  font-variant-numeric: tabular-nums;
}

.tts-engine {
  width: 84px;
  flex-shrink: 0;
}

.tts-voice {
  width: 152px;
  max-width: 24vw;
}

.tts-custom-chip {
  display: inline-flex;
  align-items: center;
  max-width: 138px;
  height: 28px;
  padding: 0 10px;
  border-radius: var(--radius-pill);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-elevated);
  color: var(--text-secondary);
  font-size: 12px;
  cursor: pointer;
}

.tts-custom-chip:hover {
  border-color: var(--border-strong);
  color: var(--text-primary);
}

.tts-fallback-badge {
  font-size: 11px;
  color: var(--accent-warm);
  white-space: nowrap;
  padding: 0 7px;
  height: 22px;
  line-height: 20px;
  border-radius: var(--radius-pill);
  border: 1px solid rgba(230, 126, 34, 0.35);
  background-color: rgba(230, 126, 34, 0.1);
  flex-shrink: 0;
}

.tts-sleep {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  flex-shrink: 0;
}

.tts-sleep-icon {
  color: var(--text-muted);
  flex-shrink: 0;
}

.tts-sleep-select {
  width: 108px;
}

.tts-sleep-badge {
  font-size: 11.5px;
  font-weight: 500;
  color: var(--accent);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.tts-progress {
  font-size: 11.5px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
  padding: 0 2px;
}

.tts-bar-enter-active,
.tts-bar-leave-active {
  transition: opacity var(--transition-spring), transform var(--transition-spring);
}

.tts-bar-enter-from,
.tts-bar-leave-to {
  opacity: 0;
  transform: translate(-50%, 10px);
}

@media (max-width: 639px) {
  .tts-bar {
    bottom: calc(52px + var(--safe-bottom));
    max-width: calc(100% - 16px - var(--safe-left) - var(--safe-right));
    overflow-x: auto;
    scrollbar-width: none;
    -webkit-overflow-scrolling: touch;
  }

  .tts-bar::-webkit-scrollbar {
    display: none;
  }

  .tts-controls,
  .tts-select,
  .tts-btn,
  .tts-play-btn,
  .tts-custom-chip {
    flex-shrink: 0;
  }
}
</style>
