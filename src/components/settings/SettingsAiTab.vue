<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from "vue";
import { ChevronDown, ChevronRight, RefreshCw } from "lucide-vue-next";
import { AI_PROVIDER_PRESETS, testAiConnection, type AiPresetOption } from "@/api/ai";
import { formatApiError } from "@/api/client";
import { settingsStore } from "@/stores/settings";
import { DEFAULT_AI_SYSTEM_PROMPT } from "@/types";

const s = settingsStore.state;

const aiBaseUrlDraft = ref(s.data.aiBaseUrl || "");
const aiApiKeyDraft = ref(s.data.aiApiKey || "");
const aiModelDraft = ref(s.data.aiModel || "");
const aiSystemPromptDraft = ref(s.data.aiSystemPrompt || DEFAULT_AI_SYSTEM_PROMPT);
const aiPromptExpanded = ref(false);
const aiTesting = ref(false);
const aiNotice = ref<string | null>(null);
const aiNoticeError = ref(false);

watch(
  () => [s.data.aiBaseUrl, s.data.aiApiKey, s.data.aiModel, s.data.aiSystemPrompt],
  () => {
    aiBaseUrlDraft.value = s.data.aiBaseUrl || "";
    aiApiKeyDraft.value = s.data.aiApiKey || "";
    aiModelDraft.value = s.data.aiModel || "";
    aiSystemPromptDraft.value = s.data.aiSystemPrompt || DEFAULT_AI_SYSTEM_PROMPT;
  },
);

async function saveAiDraft(silent = false): Promise<boolean> {
  const nextUrl = aiBaseUrlDraft.value.trim();
  const nextKey = aiApiKeyDraft.value.trim();
  const nextModel = aiModelDraft.value.trim();
  const nextPrompt = aiSystemPromptDraft.value.trim() || DEFAULT_AI_SYSTEM_PROMPT;
  if (
    nextUrl === s.data.aiBaseUrl &&
    nextKey === s.data.aiApiKey &&
    nextModel === s.data.aiModel &&
    nextPrompt === s.data.aiSystemPrompt
  ) {
    return true;
  }
  const saved = await settingsStore.patch(
    {
      aiBaseUrl: nextUrl,
      aiApiKey: nextKey,
      aiModel: nextModel,
      aiSystemPrompt: nextPrompt,
    },
    silent,
  );
  if (saved) {
    aiBaseUrlDraft.value = saved.aiBaseUrl;
    aiApiKeyDraft.value = saved.aiApiKey;
    aiModelDraft.value = saved.aiModel;
    aiSystemPromptDraft.value = saved.aiSystemPrompt;
    return true;
  }
  return false;
}

function applyAiPreset(preset: AiPresetOption) {
  aiBaseUrlDraft.value = preset.baseUrl;
  aiModelDraft.value = preset.model;
  aiNotice.value = null;
  aiNoticeError.value = false;
  void saveAiDraft();
}

function resetAiSystemPrompt() {
  aiSystemPromptDraft.value = DEFAULT_AI_SYSTEM_PROMPT;
  void saveAiDraft();
}

async function handleTestAiConnection() {
  if (aiTesting.value) return;
  aiNotice.value = null;
  aiNoticeError.value = false;
  const ok = await saveAiDraft(true);
  if (!ok) {
    aiNotice.value = "AI 接口地址需以 http:// 或 https:// 开头";
    aiNoticeError.value = true;
    return;
  }
  aiTesting.value = true;
  try {
    const message = await testAiConnection();
    aiNotice.value = message;
    aiNoticeError.value = false;
  } catch (err) {
    aiNotice.value = formatApiError(err, "AI 接口连接测试失败");
    aiNoticeError.value = true;
  } finally {
    aiTesting.value = false;
  }
}

function flushDrafts() {
  void saveAiDraft(true);
}

onBeforeUnmount(flushDrafts);

defineExpose({ flushDrafts });
</script>

<template>
  <div class="tab-panel">
    <section class="section">
      <div class="section-head-row">
        <h3 class="section-title">AI 阅读小助手</h3>
        <button
          type="button"
          class="btn check-update-btn"
          :disabled="aiTesting"
          @click="void handleTestAiConnection()"
        >
          <RefreshCw :size="13" :stroke-width="1.6" :class="{ 'is-spinning': aiTesting }" />
          <span>{{ aiTesting ? "测试中…" : "测试连接" }}</span>
        </button>
      </div>

      <div class="preset-row">
        <span class="preset-label">快速填充：</span>
        <button
          v-for="preset in AI_PROVIDER_PRESETS"
          :key="preset.label"
          type="button"
          class="preset-chip"
          :class="{ 'is-active': aiBaseUrlDraft.trim() === preset.baseUrl }"
          @click="applyAiPreset(preset)"
        >
          {{ preset.label }}
        </button>
      </div>

      <div class="field-stack">
        <label class="field-label" for="ai-base-url">接口地址（Base URL）</label>
        <input
          id="ai-base-url"
          v-model="aiBaseUrlDraft"
          type="text"
          class="text-input"
          placeholder="https://api.deepseek.com/v1"
          @blur="void saveAiDraft()"
          @keydown.enter.prevent="void saveAiDraft()"
        />
      </div>

      <div class="field-grid-2">
        <div class="field-stack">
          <label class="field-label" for="ai-model">模型名称（Model）</label>
          <input
            id="ai-model"
            v-model="aiModelDraft"
            type="text"
            class="text-input"
            placeholder="deepseek-chat"
            @blur="void saveAiDraft()"
            @keydown.enter.prevent="void saveAiDraft()"
          />
        </div>
        <div class="field-stack">
          <label class="field-label" for="ai-api-key">API Key</label>
          <input
            id="ai-api-key"
            v-model="aiApiKeyDraft"
            type="password"
            class="text-input"
            placeholder="本地服务可留空"
            @blur="void saveAiDraft()"
            @keydown.enter.prevent="void saveAiDraft()"
          />
        </div>
      </div>

      <div class="collapse-row">
        <button
          type="button"
          class="collapse-toggle"
          @click="aiPromptExpanded = !aiPromptExpanded"
        >
          <ChevronDown v-if="aiPromptExpanded" :size="13" :stroke-width="1.6" />
          <ChevronRight v-else :size="13" :stroke-width="1.6" />
          <span>系统提示词（System Prompt）</span>
        </button>
        <button
          v-if="aiPromptExpanded"
          type="button"
          class="reset-inline-btn"
          @click="resetAiSystemPrompt"
        >
          恢复默认
        </button>
      </div>

      <textarea
        v-if="aiPromptExpanded"
        v-model="aiSystemPromptDraft"
        class="prompt-textarea"
        rows="4"
        maxlength="2000"
        @blur="void saveAiDraft()"
      />

      <p class="section-desc">
        支持 OpenAI 兼容的 /chat/completions 接口；API Key 使用 Windows DPAPI 加密存储，导出备份与云同步时严格隔离。
      </p>
      <p v-if="aiNotice" class="update-notice" :class="{ 'is-error': aiNoticeError }">
        {{ aiNotice }}
      </p>
    </section>
  </div>
</template>
