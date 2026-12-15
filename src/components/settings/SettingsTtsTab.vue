<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from "vue";
import { DEFAULT_EDGE_VOICES } from "@/api/tts";
import { settingsStore } from "@/stores/settings";
import type { TtsEngineId } from "@/types";

const TTS_ENGINES: { value: TtsEngineId; label: string }[] = [
  { value: "local", label: "本地离线" },
  { value: "edge", label: "微软在线" },
  { value: "custom", label: "自定义接口" },
];

const s = settingsStore.state;

const ttsCustomUrlDraft = ref(s.data.ttsCustomUrl || "");
const ttsCustomKeyDraft = ref(s.data.ttsCustomKey || "");
const ttsCustomModelDraft = ref(s.data.ttsCustomModel || "");
const ttsCustomVoiceDraft = ref(s.data.ttsCustomVoice || "");
const ttsNotice = ref<string | null>(null);

watch(
  () => [s.data.ttsCustomUrl, s.data.ttsCustomKey, s.data.ttsCustomModel, s.data.ttsCustomVoice],
  () => {
    ttsCustomUrlDraft.value = s.data.ttsCustomUrl || "";
    ttsCustomKeyDraft.value = s.data.ttsCustomKey || "";
    ttsCustomModelDraft.value = s.data.ttsCustomModel || "";
    ttsCustomVoiceDraft.value = s.data.ttsCustomVoice || "";
  },
);

function setTtsEngine(engine: TtsEngineId) {
  ttsNotice.value = null;
  if (s.data.ttsEngine === engine) return;
  void settingsStore.patch({ ttsEngine: engine });
}

async function saveTtsCustomDraft(silent = false): Promise<boolean> {
  const nextUrl = ttsCustomUrlDraft.value.trim();
  const nextKey = ttsCustomKeyDraft.value;
  const nextModel = ttsCustomModelDraft.value.trim();
  const nextVoice = ttsCustomVoiceDraft.value.trim();
  if (
    nextUrl === s.data.ttsCustomUrl &&
    nextKey === s.data.ttsCustomKey &&
    nextModel === s.data.ttsCustomModel &&
    nextVoice === s.data.ttsCustomVoice
  ) {
    ttsNotice.value = null;
    return true;
  }
  const saved = await settingsStore.patch(
    {
      ttsCustomUrl: nextUrl,
      ttsCustomKey: nextKey,
      ttsCustomModel: nextModel,
      ttsCustomVoice: nextVoice,
    },
    silent,
  );
  if (saved) {
    ttsCustomUrlDraft.value = saved.ttsCustomUrl;
    ttsCustomKeyDraft.value = saved.ttsCustomKey;
    ttsCustomModelDraft.value = saved.ttsCustomModel;
    ttsCustomVoiceDraft.value = saved.ttsCustomVoice;
    ttsNotice.value = null;
    return true;
  }
  if (silent) {
    ttsNotice.value = "自定义 TTS 接口地址需以 http:// 或 https:// 开头";
  }
  return false;
}

function flushDrafts() {
  void saveTtsCustomDraft(true);
}

onBeforeUnmount(flushDrafts);

defineExpose({ flushDrafts });
</script>

<template>
  <div class="tab-panel">
    <section class="section">
      <h3 class="section-title">听书语音引擎</h3>

      <div class="setting-row">
        <div class="setting-label">默认语音引擎</div>
        <div class="seg-group">
          <button
            v-for="item in TTS_ENGINES"
            :key="item.value"
            type="button"
            class="seg-btn"
            :class="{ 'is-active': s.data.ttsEngine === item.value }"
            @click="setTtsEngine(item.value)"
          >
            {{ item.label }}
          </button>
        </div>
      </div>

      <p class="section-desc">
        默认优先使用 Windows 本地离线语音；切换为在线或自定义引擎后，若遇断网或接口异常将自动降级回本地离线语音续读。
      </p>

      <div v-if="s.data.ttsEngine === 'edge'" class="field-stack">
        <label class="field-label" for="tts-edge-voice">微软在线神经音色</label>
        <select
          id="tts-edge-voice"
          class="text-input"
          :value="s.data.ttsEdgeVoice"
          @change="
            settingsStore.patch({ ttsEdgeVoice: ($event.target as HTMLSelectElement).value })
          "
        >
          <option v-for="v in DEFAULT_EDGE_VOICES" :key="v.id" :value="v.id">
            {{ v.label }}
          </option>
        </select>
      </div>

      <template v-else-if="s.data.ttsEngine === 'custom'">
        <div class="field-stack">
          <label class="field-label" for="tts-custom-url">OpenAI 兼容接口地址</label>
          <input
            id="tts-custom-url"
            v-model="ttsCustomUrlDraft"
            type="text"
            class="text-input"
            placeholder="http://127.0.0.1:8880"
            @blur="void saveTtsCustomDraft()"
            @keydown.enter.prevent="void saveTtsCustomDraft()"
          />
        </div>
        <div class="field-stack">
          <label class="field-label" for="tts-custom-key">API Key（可选）</label>
          <input
            id="tts-custom-key"
            v-model="ttsCustomKeyDraft"
            type="password"
            class="text-input"
            placeholder="加密存储，不随备份导出"
            @blur="void saveTtsCustomDraft()"
            @keydown.enter.prevent="void saveTtsCustomDraft()"
          />
        </div>
        <div class="field-grid-2">
          <div class="field-stack">
            <label class="field-label" for="tts-custom-model">模型名称</label>
            <input
              id="tts-custom-model"
              v-model="ttsCustomModelDraft"
              type="text"
              class="text-input"
              placeholder="tts-1"
              @blur="void saveTtsCustomDraft()"
              @keydown.enter.prevent="void saveTtsCustomDraft()"
            />
          </div>
          <div class="field-stack">
            <label class="field-label" for="tts-custom-voice">音色名称</label>
            <input
              id="tts-custom-voice"
              v-model="ttsCustomVoiceDraft"
              type="text"
              class="text-input"
              placeholder="alloy"
              @blur="void saveTtsCustomDraft()"
              @keydown.enter.prevent="void saveTtsCustomDraft()"
            />
          </div>
        </div>
        <p class="section-desc">
          兼容本机 Kokoro / Fish-Speech / GPT-SoVITS 或云端接口；仅填写基础地址或 /v1 时将自动补全 /v1/audio/speech。
        </p>
        <p v-if="ttsNotice" class="update-notice is-error">{{ ttsNotice }}</p>
      </template>
    </section>
  </div>
</template>
