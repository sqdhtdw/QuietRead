<script setup lang="ts">
import { computed } from "vue";
import { Pause, Play, SkipBack, SkipForward, Square, Timer } from "lucide-vue-next";
import {
  TTS_RATES,
  TTS_SLEEP_OPTIONS,
  type TtsSleepMode,
  type TtsVoiceOption,
} from "@/composables/useTts";

const props = defineProps<{
  visible: boolean;
  isPlaying: boolean;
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
  changeRate: [rate: number];
  changeVoice: [voiceURI: string];
  changeSleep: [mode: TtsSleepMode];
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
    <div v-if="visible" class="tts-bar" role="region" aria-label="离线听书控制栏">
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
        class="tts-select tts-voice"
        :value="voiceURI"
        title="系统语音包"
        aria-label="系统语音包"
        @change="emit('changeVoice', ($event.target as HTMLSelectElement).value)"
      >
        <option v-if="voices.length === 0" value="">无可用语音</option>
        <optgroup v-if="chineseVoices.length > 0" label="中文语音">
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
/* 严禁使用 backdrop-filter 与重投影 */
.tts-bar {
  position: absolute;
  left: 50%;
  bottom: 40px;
  transform: translateX(-50%);
  z-index: 25;
  display: inline-flex;
  align-items: center;
  gap: 8px;
  max-width: calc(100% - 32px);
  height: 40px;
  padding: 0 10px;
  border-radius: var(--radius-md);
  border: 1px solid var(--border-strong);
  background-color: var(--bg-elevated);
  box-shadow: var(--shadow-subtle);
  will-change: transform, opacity;
}

.tts-controls {
  display: inline-flex;
  align-items: center;
  gap: 2px;
}

.tts-btn {
  width: 26px;
  height: 26px;
}

.tts-play-btn {
  width: 28px;
  height: 28px;
  background-color: var(--accent);
  color: var(--accent-contrast);
}

.tts-play-btn:hover {
  background-color: var(--accent);
  color: var(--accent-contrast);
  opacity: 0.9;
}

.tts-divider {
  width: 1px;
  height: 16px;
  background-color: var(--border-subtle);
}

.tts-select {
  height: 26px;
  padding: 0 6px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-size: 12px;
  cursor: pointer;
}

.tts-rate {
  width: 62px;
  font-variant-numeric: tabular-nums;
}

.tts-voice {
  width: 152px;
  max-width: 24vw;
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
  width: 106px;
}

.tts-sleep-badge {
  font-size: 11.5px;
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
  transition: opacity var(--transition-fast), transform var(--transition-fast);
}

.tts-bar-enter-from,
.tts-bar-leave-to {
  opacity: 0;
  transform: translate(-50%, 10px);
}
</style>
