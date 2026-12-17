<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  ChevronDown,
  ChevronRight,
  Copy,
  MessageSquare,
  RefreshCw,
  SendHorizontal,
  Settings,
  Square,
  Trash2,
  Users,
  X,
} from "lucide-vue-next";
import {
  AI_CONTEXT_CHAR_LIMIT,
  AI_HISTORY_LIMIT,
  cancelAiChatStream,
  clearBookAiMessages,
  generateBookAiRecap,
  getBookAiRecap,
  isAiConfigured,
  listBookAiMessages,
  startAiChatStream,
} from "@/api/ai";
import { formatApiError } from "@/api/client";
import DrawerShell from "@/components/layout/DrawerShell.vue";
import { settingsStore } from "@/stores/settings";
import { toastStore } from "@/stores/toast";
import type {
  AiHistoryMessage,
  AiStreamChunkEvent,
  AiStreamDoneEvent,
  AiStreamErrorEvent,
  BookAiCharacter,
  BookAiMessage,
  BookAiRecap,
  ChapterMeta,
} from "@/types";
import { formatDateTime } from "@/utils/format";

type DrawerTab = "chat" | "recap";
type ContextMode = "chapter" | "quote";

const QUICK_PROMPTS: { label: string; prompt: string; preferChapter: boolean }[] = [
  { label: "本章速览", prompt: "请用简洁条目概括这一章的主要情节与关键推进。", preferChapter: true },
  { label: "人物关系", prompt: "请梳理出现的主要人物及其态度、立场或关系变化。", preferChapter: true },
  { label: "细节解析", prompt: "请分析这段内容中的伏笔、潜台词或值得留意的细节。", preferChapter: false },
];

const props = defineProps<{
  open: boolean;
  bookId: string | null;
  chapterIndex: number;
  chapters: ChapterMeta[];
  chapterText: string;
  pendingQuote: string;
  pendingQuoteToken: number;
}>();

const emit = defineEmits<{
  close: [];
  openSettings: [];
}>();

const s = settingsStore.state;
const drawerTab = ref<DrawerTab>("chat");
const messages = ref<BookAiMessage[]>([]);
const loadingHistory = ref(false);
const loadedBookId = ref<string | null>(null);
const contextMode = ref<ContextMode>("chapter");
const quoteDraft = ref("");
const inputDraft = ref("");
const confirmClear = ref(false);
const clearing = ref(false);

const streaming = ref(false);
const activeRequestId = ref<string | null>(null);
const streamingContent = ref("");
const streamingChapterIndex = ref(0);
const streamError = ref<string | null>(null);
const showQuoteFull = ref(false);

// 阶段前情提要与角色卡片状态（与普通对话历史解耦持久化）
const recap = ref<BookAiRecap | null>(null);
const recapLoading = ref(false);
const recapLoadedBookId = ref<string | null>(null);
const recapGenerating = ref(false);
const recapRequestId = ref<string | null>(null);
const recapError = ref<string | null>(null);

const listRef = ref<HTMLElement | null>(null);
const inputRef = ref<HTMLTextAreaElement | null>(null);
const unlisteners: UnlistenFn[] = [];
let loadSeq = 0;
let recapLoadSeq = 0;
let reqSeq = 0;

const configState = computed(() =>
  isAiConfigured({
    aiBaseUrl: s.data.aiBaseUrl,
    aiApiKey: s.data.aiApiKey,
    aiModel: s.data.aiModel,
  }),
);

const chapterChars = computed(() => Array.from(props.chapterText.trim()).length);
const isChapterTruncated = computed(
  () => contextMode.value === "chapter" && chapterChars.value > AI_CONTEXT_CHAR_LIMIT,
);
const canSend = computed(
  () =>
    Boolean(props.bookId) &&
    configState.value.ready &&
    !streaming.value &&
    inputDraft.value.trim().length > 0,
);

const parsedCharacters = computed<BookAiCharacter[]>(() => {
  const raw = recap.value?.charactersJson?.trim();
  if (!raw) return [];
  try {
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter((item): item is Record<string, unknown> => Boolean(item && typeof item === "object"))
      .map((item) => ({
        name: typeof item.name === "string" ? item.name.trim() : "",
        role: typeof item.role === "string" ? item.role.trim() : "",
        relations: typeof item.relations === "string" ? item.relations.trim() : "",
        status: typeof item.status === "string" ? item.status.trim() : "",
      }))
      .filter((item) => item.name.length > 0);
  } catch {
    return [];
  }
});

const recapNeedsUpdate = computed(
  () => Boolean(recap.value && props.chapterIndex > recap.value.upToChapterIndex),
);

function chapterLabel(index: number): string {
  const found = props.chapters.find((c) => c.chapterIndex === index);
  if (found?.title?.trim()) return found.title.trim();
  return `第 ${index + 1} 章`;
}

function truncateQuotePreview(raw: string, limit = 120): string {
  const chars = Array.from(raw.trim());
  if (chars.length <= limit) return raw.trim();
  return `${chars.slice(0, limit).join("")}…`;
}

function sliceContextText(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return "";
  const chars = Array.from(trimmed);
  if (chars.length <= AI_CONTEXT_CHAR_LIMIT) return trimmed;
  return chars.slice(0, AI_CONTEXT_CHAR_LIMIT).join("");
}

function scrollToBottom() {
  void nextTick(() => {
    const el = listRef.value;
    if (el) {
      el.scrollTop = el.scrollHeight;
    }
  });
}

function cancelActiveIfAny() {
  const reqId = activeRequestId.value;
  if (reqId) {
    void cancelAiChatStream(reqId);
  }
}

function cancelRecapIfAny() {
  const reqId = recapRequestId.value;
  if (reqId) {
    void cancelAiChatStream(reqId);
  }
}

function resetStreamUi() {
  streaming.value = false;
  activeRequestId.value = null;
  streamingContent.value = "";
}

async function loadRecap(bookId: string | null) {
  recapError.value = null;
  if (!bookId) {
    recap.value = null;
    recapLoadedBookId.value = null;
    return;
  }
  const seq = ++recapLoadSeq;
  recapLoading.value = true;
  try {
    const data = await getBookAiRecap(bookId);
    if (seq !== recapLoadSeq || props.bookId !== bookId) return;
    recap.value = data;
    recapLoadedBookId.value = bookId;
  } catch (err) {
    if (seq !== recapLoadSeq) return;
    toastStore.error(formatApiError(err, "读取阶段前情提要失败"));
  } finally {
    if (seq === recapLoadSeq) {
      recapLoading.value = false;
    }
  }
}

async function handleGenerateRecap() {
  const bookId = props.bookId;
  if (!bookId || recapGenerating.value) return;
  if (!configState.value.ready) {
    toastStore.info(configState.value.reason);
    return;
  }

  const requestId = `recap-${Date.now()}-${++reqSeq}`;
  recapError.value = null;
  recapGenerating.value = true;
  recapRequestId.value = requestId;

  try {
    const saved = await generateBookAiRecap({
      requestId,
      bookId,
      currentChapterIndex: props.chapterIndex,
    });
    if (props.bookId === bookId && recapRequestId.value === requestId) {
      recap.value = saved;
      recapLoadedBookId.value = bookId;
      toastStore.success(`已更新至 ${chapterLabel(saved.upToChapterIndex)}`);
    }
  } catch (err) {
    if (recapRequestId.value === requestId) {
      const msg = formatApiError(err, "生成阶段前情提要失败");
      if (!msg.includes("已取消")) {
        recapError.value = msg;
        toastStore.error(msg);
      }
    }
  } finally {
    if (recapRequestId.value === requestId) {
      recapGenerating.value = false;
      recapRequestId.value = null;
    }
  }
}

function handleStopRecap() {
  cancelRecapIfAny();
}

function formatRecapPlainText(includeSummary: boolean, includeCharacters: boolean): string {
  if (!recap.value) return "";
  const sections: string[] = [];
  if (includeSummary && recap.value.summaryText.trim()) {
    sections.push(
      `【阶段前情提要（截至 ${chapterLabel(recap.value.upToChapterIndex)}）】\n${recap.value.summaryText.trim()}`,
    );
  }
  if (includeCharacters && parsedCharacters.value.length > 0) {
    const lines = parsedCharacters.value.map((c) => {
      const parts = [c.name];
      if (c.role) parts.push(`身份/立场：${c.role}`);
      if (c.relations) parts.push(`关键关联：${c.relations}`);
      if (c.status) parts.push(`当前状态：${c.status}`);
      return `- ${parts.join("｜")}`;
    });
    sections.push(`【核心人物卡片】\n${lines.join("\n")}`);
  }
  return sections.join("\n\n");
}

async function handleCopyRecap(mode: "all" | "summary" | "characters") {
  const text =
    mode === "summary"
      ? formatRecapPlainText(true, false)
      : mode === "characters"
        ? formatRecapPlainText(false, true)
        : formatRecapPlainText(true, true);
  if (!text) return;
  try {
    await navigator.clipboard.writeText(text);
    toastStore.info(
      mode === "summary"
        ? "已复制阶段提要"
        : mode === "characters"
          ? "已复制角色卡片"
          : "已复制提要与角色卡",
    );
  } catch {
    toastStore.error("复制失败，请手动选中文本复制");
  }
}

async function loadHistory(bookId: string | null) {
  confirmClear.value = false;
  streamError.value = null;
  if (!bookId) {
    messages.value = [];
    loadedBookId.value = null;
    return;
  }
  const seq = ++loadSeq;
  loadingHistory.value = true;
  try {
    const list = await listBookAiMessages(bookId);
    if (seq !== loadSeq || props.bookId !== bookId) return;
    messages.value = list;
    loadedBookId.value = bookId;
    scrollToBottom();
  } catch (err) {
    if (seq !== loadSeq) return;
    toastStore.error(formatApiError(err, "读取 AI 对话记录失败"));
  } finally {
    if (seq === loadSeq) {
      loadingHistory.value = false;
    }
  }
}

async function handleSend(customPrompt?: string) {
  const bookId = props.bookId;
  if (!bookId || streaming.value) return;
  if (!configState.value.ready) {
    toastStore.info(configState.value.reason);
    return;
  }

  const prompt = (customPrompt ?? inputDraft.value).trim();
  if (!prompt) return;

  const quote = quoteDraft.value.trim();
  if (contextMode.value === "quote" && !quote) {
    toastStore.info("请先在正文中划选引用片段，或切换为「附带本章正文」");
    return;
  }

  const historyMessages: AiHistoryMessage[] = messages.value
    .slice(-AI_HISTORY_LIMIT)
    .map((m) => ({ role: m.role, content: m.content }));
  const contextText = contextMode.value === "chapter" ? sliceContextText(props.chapterText) : "";
  const requestId = `ai-${Date.now()}-${++reqSeq}`;

  streamError.value = null;
  confirmClear.value = false;
  activeRequestId.value = requestId;
  streaming.value = true;
  streamingContent.value = "";
  streamingChapterIndex.value = props.chapterIndex;

  const previousInput = inputDraft.value;
  const previousQuote = quoteDraft.value;
  if (customPrompt === undefined) {
    inputDraft.value = "";
  }
  quoteDraft.value = "";
  showQuoteFull.value = false;

  try {
    const savedUser = await startAiChatStream({
      requestId,
      bookId,
      chapterIndex: props.chapterIndex,
      quoteText: quote,
      userPrompt: prompt,
      contextText,
      historyMessages,
    });
    if (props.bookId === bookId) {
      messages.value.push(savedUser);
      scrollToBottom();
    }
  } catch (err) {
    resetStreamUi();
    if (customPrompt === undefined) {
      inputDraft.value = previousInput;
    }
    quoteDraft.value = previousQuote;
    const msg = formatApiError(err, "发起 AI 对话失败");
    streamError.value = msg;
    toastStore.error(msg);
  }
}

function handleQuickPrompt(item: { label: string; prompt: string; preferChapter: boolean }) {
  if (streaming.value) return;
  if (item.preferChapter && !quoteDraft.value.trim()) {
    contextMode.value = "chapter";
  } else if (!quoteDraft.value.trim() && contextMode.value === "quote") {
    contextMode.value = "chapter";
  }
  void handleSend(item.prompt);
}

function handleStop() {
  cancelActiveIfAny();
}

function handleInputKeyDown(event: KeyboardEvent) {
  if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
    event.preventDefault();
    void handleSend();
  }
}

async function handleClearHistory() {
  const bookId = props.bookId;
  if (!bookId || clearing.value || streaming.value) return;
  clearing.value = true;
  try {
    await clearBookAiMessages(bookId);
    if (props.bookId === bookId) {
      messages.value = [];
      streamError.value = null;
      confirmClear.value = false;
    }
    toastStore.info("已清空本书对话记录");
  } catch (err) {
    toastStore.error(formatApiError(err, "清空对话记录失败"));
  } finally {
    clearing.value = false;
  }
}

async function handleCopyMessage(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    toastStore.info("已复制回复内容");
  } catch {
    toastStore.error("复制失败，请手动选中文本复制");
  }
}

watch(
  () => props.bookId,
  (nextId, prevId) => {
    if (prevId && nextId !== prevId) {
      cancelActiveIfAny();
      cancelRecapIfAny();
      resetStreamUi();
      recapGenerating.value = false;
      recapRequestId.value = null;
      recapError.value = null;
      quoteDraft.value = "";
      inputDraft.value = "";
      showQuoteFull.value = false;
    }
    void loadHistory(nextId);
    void loadRecap(nextId);
  },
  { immediate: true },
);

watch(
  () => props.open,
  (isOpen) => {
    confirmClear.value = false;
    if (isOpen) {
      if (props.bookId && loadedBookId.value !== props.bookId && !loadingHistory.value) {
        void loadHistory(props.bookId);
      } else if (drawerTab.value === "chat") {
        scrollToBottom();
      }
      if (props.bookId && recapLoadedBookId.value !== props.bookId && !recapLoading.value) {
        void loadRecap(props.bookId);
      }
      if (configState.value.ready && drawerTab.value === "chat") {
        void nextTick(() => inputRef.value?.focus());
      }
    }
  },
);

watch(
  () => props.pendingQuoteToken,
  (token) => {
    if (token <= 0) return;
    const trimmed = props.pendingQuote.trim();
    if (!trimmed) return;
    drawerTab.value = "chat";
    quoteDraft.value = trimmed;
    showQuoteFull.value = false;
    contextMode.value = "quote";
    streamError.value = null;
    if (props.open && configState.value.ready) {
      void nextTick(() => inputRef.value?.focus());
    }
  },
);

onMounted(async () => {
  try {
    unlisteners.push(
      await listen<AiStreamChunkEvent>("ai://stream-chunk", (event) => {
        const payload = event.payload;
        if (payload.requestId !== activeRequestId.value) return;
        streamingContent.value += payload.delta;
        scrollToBottom();
      }),
    );
    unlisteners.push(
      await listen<AiStreamDoneEvent>("ai://stream-done", (event) => {
        const payload = event.payload;
        if (payload.requestId !== activeRequestId.value) return;
        if (payload.message && payload.bookId === props.bookId) {
          messages.value.push(payload.message);
        }
        resetStreamUi();
        scrollToBottom();
      }),
    );
    unlisteners.push(
      await listen<AiStreamErrorEvent>("ai://stream-error", (event) => {
        const payload = event.payload;
        if (payload.requestId !== activeRequestId.value) return;
        if (payload.partialMessage && payload.bookId === props.bookId) {
          messages.value.push(payload.partialMessage);
        }
        streamError.value = payload.message;
        resetStreamUi();
        scrollToBottom();
      }),
    );
  } catch {
    // 忽略非 Tauri 预览环境
  }
});

onBeforeUnmount(() => {
  cancelActiveIfAny();
  cancelRecapIfAny();
  while (unlisteners.length > 0) {
    unlisteners.pop()?.();
  }
});
</script>

<template>
  <DrawerShell :open="open" title="AI 小助手" side="right" :width="384" @close="emit('close')">
    <template #header-extra>
      <template v-if="configState.ready && drawerTab === 'chat' && messages.length > 0">
        <div v-if="confirmClear" class="clear-confirm">
          <button
            type="button"
            class="mini-link is-danger"
            :disabled="clearing || streaming"
            @click="void handleClearHistory()"
          >
            {{ clearing ? "清空中…" : "确认清空" }}
          </button>
          <button
            type="button"
            class="mini-link"
            :disabled="clearing"
            @click="confirmClear = false"
          >
            取消
          </button>
        </div>
        <button
          v-else
          type="button"
          class="icon-btn"
          title="清空本书对话记录"
          aria-label="清空本书对话记录"
          :disabled="streaming"
          @click="confirmClear = true"
        >
          <Trash2 :size="14" :stroke-width="1.6" />
        </button>
      </template>
      <button
        type="button"
        class="icon-btn"
        title="AI 接口配置"
        aria-label="AI 接口配置"
        @click="emit('openSettings')"
      >
        <Settings :size="14" :stroke-width="1.6" />
      </button>
    </template>

    <!-- 未配置引导态 -->
    <div v-if="!configState.ready" class="ai-guide-wrap">
      <div class="ai-guide-card">
        <h3 class="guide-title">配置你的 AI 阅读助手</h3>
        <p class="guide-desc">
          QuietRead 不内置账号或密钥。请填写任意兼容 OpenAI 协议的接口地址、模型名称与 API Key（本地回环服务可留空密钥），密钥将通过 Windows DPAPI 加密存储在本地且不随备份导出。
        </p>
        <p class="guide-reason">{{ configState.reason }}</p>
        <button type="button" class="btn btn-primary" @click="emit('openSettings')">
          <Settings :size="13" :stroke-width="1.6" />
          <span>前往配置</span>
        </button>
      </div>
    </div>

    <!-- 已配置态：对话 / 前情与角色双模式 -->
    <div v-else class="ai-shell">
      <nav class="mode-tabs" role="tablist" aria-label="AI 助手模式">
        <button
          type="button"
          role="tab"
          class="mode-tab"
          :class="{ 'is-active': drawerTab === 'chat' }"
          :aria-selected="drawerTab === 'chat'"
          @click="drawerTab = 'chat'"
        >
          <MessageSquare :size="13" :stroke-width="1.6" />
          <span>对话</span>
        </button>
        <button
          type="button"
          role="tab"
          class="mode-tab"
          :class="{ 'is-active': drawerTab === 'recap' }"
          :aria-selected="drawerTab === 'recap'"
          @click="drawerTab = 'recap'"
        >
          <Users :size="13" :stroke-width="1.6" />
          <span>前情与角色</span>
        </button>
      </nav>

      <!-- 模式一：流式阅读对话 -->
      <template v-if="drawerTab === 'chat'">
        <div class="ai-toolbar">
        <div class="quick-row">
          <button
            v-for="item in QUICK_PROMPTS"
            :key="item.label"
            type="button"
            class="quick-chip"
            :disabled="streaming"
            @click="handleQuickPrompt(item)"
          >
            {{ item.label }}
          </button>
        </div>

        <div class="context-bar">
          <div class="seg-group" role="group" aria-label="上下文范围">
            <button
              type="button"
              class="seg-btn"
              :class="{ 'is-active': contextMode === 'chapter' }"
              :disabled="streaming"
              @click="contextMode = 'chapter'"
            >
              附带本章正文
            </button>
            <button
              type="button"
              class="seg-btn"
              :class="{ 'is-active': contextMode === 'quote' }"
              :disabled="streaming"
              @click="contextMode = 'quote'"
            >
              仅针对引用片段
            </button>
          </div>
          <span class="model-tag text-ellipsis" :title="s.data.aiModel">
            {{ s.data.aiModel }}
          </span>
        </div>

        <p v-if="isChapterTruncated" class="context-hint">
          本章共约 {{ chapterChars.toLocaleString() }} 字，发送时将截取前 {{ AI_CONTEXT_CHAR_LIMIT.toLocaleString() }} 字。
        </p>
      </div>

      <div ref="listRef" class="msg-list">
        <div v-if="loadingHistory" class="empty-state">
          <p class="empty-text">正在加载对话记录…</p>
        </div>

        <div v-else-if="messages.length === 0 && !streaming" class="empty-state">
          <p class="empty-text">暂无对话记录</p>
          <p class="empty-sub">点击上方快捷指令，或在正文中划词选择「问 AI」。记录将按书籍保存在本地。</p>
        </div>

        <template v-else>
          <article
            v-for="msg in messages"
            :key="msg.id"
            class="msg-item"
            :class="msg.role === 'user' ? 'is-user' : 'is-assistant'"
          >
            <header class="msg-meta">
              <span class="msg-role">{{ msg.role === "user" ? "我" : "助手" }}</span>
              <span class="msg-chapter text-ellipsis" :title="chapterLabel(msg.chapterIndex)">
                {{ chapterLabel(msg.chapterIndex) }}
              </span>
              <button
                v-if="msg.role === 'assistant'"
                type="button"
                class="icon-btn copy-btn"
                title="复制回复"
                aria-label="复制回复"
                @click="void handleCopyMessage(msg.content)"
              >
                <Copy :size="12" :stroke-width="1.6" />
              </button>
            </header>
            <blockquote v-if="msg.quoteText" class="msg-quote">
              {{ truncateQuotePreview(msg.quoteText, 180) }}
            </blockquote>
            <div class="msg-body">{{ msg.content }}</div>
          </article>

          <article v-if="streaming" class="msg-item is-assistant is-streaming" aria-live="polite">
            <header class="msg-meta">
              <span class="msg-role">助手</span>
              <span class="msg-chapter text-ellipsis">
                {{ chapterLabel(streamingChapterIndex) }}
              </span>
              <span class="stream-state">生成中…</span>
            </header>
            <div class="msg-body">{{ streamingContent || "正在思考…" }}</div>
          </article>
        </template>

        <p v-if="streamError" class="error-banner">{{ streamError }}</p>
      </div>

      <footer class="composer">
        <div v-if="quoteDraft" class="quote-box">
          <button
            type="button"
            class="quote-toggle"
            :title="showQuoteFull ? '收起引用' : '展开引用'"
            @click="showQuoteFull = !showQuoteFull"
          >
            <ChevronDown v-if="showQuoteFull" :size="12" :stroke-width="1.6" />
            <ChevronRight v-else :size="12" :stroke-width="1.6" />
            <span class="quote-label">引用片段</span>
          </button>
          <button
            type="button"
            class="icon-btn quote-remove"
            title="移除引用"
            aria-label="移除引用"
            @click="quoteDraft = ''"
          >
            <X :size="12" :stroke-width="1.6" />
          </button>
          <p class="quote-text">
            {{ showQuoteFull ? quoteDraft : truncateQuotePreview(quoteDraft, 96) }}
          </p>
        </div>

        <div class="composer-row">
          <textarea
            ref="inputRef"
            v-model="inputDraft"
            class="composer-input"
            rows="2"
            maxlength="2000"
            :disabled="streaming"
            :placeholder="
              contextMode === 'quote'
                ? '针对引用片段提问（Enter 发送，Shift+Enter 换行）'
                : '输入问题（Enter 发送，Shift+Enter 换行）'
            "
            @keydown.stop="handleInputKeyDown"
          />
          <button
            v-if="streaming"
            type="button"
            class="btn send-btn"
            title="停止生成"
            @click="handleStop"
          >
            <Square :size="12" :stroke-width="1.8" />
            <span>停止</span>
          </button>
          <button
            v-else
            type="button"
            class="btn btn-primary send-btn"
            :disabled="!canSend"
            title="发送 (Enter)"
            @click="void handleSend()"
          >
            <SendHorizontal :size="13" :stroke-width="1.6" />
            <span>发送</span>
          </button>
        </div>
      </footer>
      </template>

      <!-- 模式二：阶段前情提要与角色卡片（独立持久化） -->
      <div v-else class="recap-pane">
        <div class="recap-toolbar">
          <div class="recap-status">
            <template v-if="recap">
              <span class="recap-progress text-ellipsis" :title="chapterLabel(recap.upToChapterIndex)">
                已覆盖至：{{ chapterLabel(recap.upToChapterIndex) }}
              </span>
              <span class="recap-time">更新于 {{ formatDateTime(recap.updatedAt) }}</span>
              <p v-if="recapNeedsUpdate" class="recap-delta-hint">
                当前读至 {{ chapterLabel(chapterIndex) }}，可增量更新提要。
              </p>
            </template>
            <p v-else class="recap-delta-hint">
              整合截至当前章的正文，梳理阶段剧情与出场角色，绝不剧透后续，且与对话记录独立保存。
            </p>
          </div>

          <div class="recap-actions">
            <button
              v-if="recapGenerating"
              type="button"
              class="btn recap-action-btn"
              @click="handleStopRecap"
            >
              <Square :size="12" :stroke-width="1.8" />
              <span>停止生成</span>
            </button>
            <button
              v-else
              type="button"
              class="btn btn-primary recap-action-btn"
              :disabled="!bookId || recapLoading"
              @click="void handleGenerateRecap()"
            >
              <RefreshCw :size="13" :stroke-width="1.6" />
              <span>{{ recap ? "更新至当前章" : "生成至当前章" }}</span>
            </button>
            <button
              v-if="recap && !recapGenerating"
              type="button"
              class="btn recap-action-btn"
              title="一键复制阶段提要与全部角色卡片"
              @click="void handleCopyRecap('all')"
            >
              <Copy :size="13" :stroke-width="1.6" />
              <span>复制全部</span>
            </button>
          </div>
        </div>

        <div class="recap-scroll">
          <p v-if="recapError" class="error-banner">{{ recapError }}</p>

          <div v-if="recapGenerating" class="recap-loading-card" aria-live="polite">
            正在整合既有提要与截至「{{ chapterLabel(chapterIndex) }}」的近期章节，请稍候…
          </div>

          <div v-if="recapLoading && !recap" class="empty-state">
            <p class="empty-text">正在读取阶段提要…</p>
          </div>

          <div v-else-if="!recap && !recapGenerating" class="empty-state">
            <p class="empty-text">暂无前情提要与角色卡</p>
            <p class="empty-sub">
              点击上方「生成至当前章」，将按上下文预算整理截至当前阅读位置的剧情推进与核心人物。
            </p>
          </div>

          <template v-else-if="recap">
            <section class="recap-card">
              <header class="recap-card-head">
                <h4 class="recap-card-title">阶段前情提要</h4>
                <button
                  type="button"
                  class="icon-btn copy-btn"
                  title="复制阶段提要"
                  aria-label="复制阶段提要"
                  @click="void handleCopyRecap('summary')"
                >
                  <Copy :size="12" :stroke-width="1.6" />
                </button>
              </header>
              <div class="recap-summary-text">{{ recap.summaryText }}</div>
            </section>

            <section v-if="parsedCharacters.length > 0" class="recap-card">
              <header class="recap-card-head">
                <h4 class="recap-card-title">核心人物（{{ parsedCharacters.length }}）</h4>
                <button
                  type="button"
                  class="icon-btn copy-btn"
                  title="复制全部角色卡片"
                  aria-label="复制全部角色卡片"
                  @click="void handleCopyRecap('characters')"
                >
                  <Copy :size="12" :stroke-width="1.6" />
                </button>
              </header>
              <div class="character-list">
                <article
                  v-for="(ch, idx) in parsedCharacters"
                  :key="`${ch.name}-${idx}`"
                  class="character-card"
                >
                  <div class="character-head">
                    <span class="character-name">{{ ch.name }}</span>
                    <span v-if="ch.role" class="character-role">{{ ch.role }}</span>
                  </div>
                  <p v-if="ch.relations" class="character-field">
                    <span class="character-field-key">关键关联：</span>{{ ch.relations }}
                  </p>
                  <p v-if="ch.status" class="character-field">
                    <span class="character-field-key">当前状态：</span>{{ ch.status }}
                  </p>
                </article>
              </div>
            </section>

            <p v-else class="recap-fallback-note">
              当前保存为纯文本摘要，未解析出独立角色列表；需要时可再次点击「更新至当前章」。
            </p>
          </template>
        </div>
      </div>
    </div>
  </DrawerShell>
</template>

<style scoped>
.clear-confirm {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  margin-right: 4px;
}

.mini-link {
  font-size: 11.5px;
  color: var(--text-secondary);
  padding: 3px 8px;
  border-radius: var(--radius-pill);
}

.mini-link:hover:not(:disabled) {
  background-color: var(--bg-hover);
  color: var(--text-primary);
}

.mini-link.is-danger {
  color: var(--danger);
}

.mini-link:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.ai-guide-wrap {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 20px 16px;
}

.ai-guide-card {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 10px;
  width: 100%;
  padding: 18px;
  border-radius: var(--radius-md);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-elevated);
  box-shadow: var(--shadow-card);
}

.guide-title {
  margin: 0;
  font-size: 14px;
  font-weight: 600;
  color: var(--text-primary);
}

.guide-desc {
  margin: 0;
  font-size: 12px;
  line-height: 1.65;
  color: var(--text-secondary);
}

.guide-reason {
  margin: 0;
  font-size: 12px;
  color: var(--accent);
}

.ai-shell {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.ai-toolbar {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 8px 14px 10px;
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.quick-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}

.quick-chip {
  height: 26px;
  padding: 0 11px;
  border-radius: var(--radius-pill);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-elevated);
  color: var(--text-secondary);
  font-size: 12px;
  box-shadow: var(--shadow-subtle);
  transition:
    background-color var(--transition-fast),
    color var(--transition-fast),
    border-color var(--transition-fast);
}

.quick-chip:hover:not(:disabled) {
  border-color: var(--accent);
  background-color: var(--accent-soft);
  color: var(--accent);
}

.quick-chip:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.context-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.seg-group {
  display: inline-flex;
  gap: 2px;
  padding: 2px;
  border-radius: var(--radius-pill);
  background-color: var(--bg-surface);
  flex-shrink: 0;
}

.seg-btn {
  height: 22px;
  padding: 0 9px;
  border-radius: var(--radius-pill);
  font-size: 11.5px;
  color: var(--text-secondary);
  transition: background-color var(--transition-fast), color var(--transition-fast),
    box-shadow var(--transition-fast);
}

.seg-btn.is-active {
  background-color: var(--bg-elevated);
  color: var(--text-primary);
  font-weight: 600;
  box-shadow: var(--shadow-segment);
}

.seg-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.model-tag {
  font-size: 11px;
  color: var(--text-muted);
  font-family: Consolas, "Cascadia Mono", monospace;
  min-width: 0;
}

.context-hint {
  margin: 0;
  font-size: 11.5px;
  line-height: 1.45;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.msg-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  padding: 12px 14px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.empty-state {
  margin: auto 0;
  padding: 24px 12px;
  text-align: center;
}

.empty-text {
  margin: 0;
  font-size: 13px;
  font-weight: 500;
  color: var(--text-secondary);
}

.empty-sub {
  margin: 6px 0 0;
  font-size: 12px;
  line-height: 1.6;
  color: var(--text-muted);
}

.msg-item {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 11px 13px;
  border-radius: var(--radius-md);
  border: 1px solid var(--border-subtle);
  box-shadow: var(--shadow-subtle);
  user-select: text;
}

.msg-item.is-user {
  background-color: var(--accent-soft);
  border-color: rgba(0, 122, 255, 0.16);
}

.msg-item.is-assistant {
  background-color: var(--bg-elevated);
}

.msg-meta {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  user-select: none;
}

.msg-role {
  font-size: 11.5px;
  font-weight: 600;
  color: var(--text-primary);
  flex-shrink: 0;
}

.msg-item.is-user .msg-role {
  color: var(--accent);
}

.msg-chapter {
  flex: 1;
  min-width: 0;
  font-size: 11px;
  color: var(--text-muted);
}

.stream-state {
  font-size: 11px;
  font-weight: 500;
  color: var(--accent);
  flex-shrink: 0;
}

.copy-btn {
  width: 24px;
  height: 24px;
  border-radius: var(--radius-pill);
  flex-shrink: 0;
}

.msg-quote {
  margin: 0;
  padding: 6px 10px;
  border-left: 2.5px solid var(--accent-warm);
  border-radius: 0 var(--radius-xs) var(--radius-xs) 0;
  background-color: var(--bg-page);
  color: var(--text-secondary);
  font-size: 11.5px;
  line-height: 1.55;
  word-break: break-word;
}

.msg-body {
  font-size: 12.5px;
  line-height: 1.7;
  color: var(--text-primary);
  white-space: pre-wrap;
  word-break: break-word;
}

.error-banner {
  margin: 2px 0 0;
  padding: 8px 11px;
  border-radius: var(--radius-sm);
  border: 1px solid rgba(255, 59, 48, 0.35);
  background-color: rgba(255, 59, 48, 0.08);
  color: var(--danger);
  font-size: 12px;
  line-height: 1.5;
  word-break: break-word;
}

.composer {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px 14px 12px;
  border-top: 1px solid var(--border-subtle);
  background-color: transparent;
  flex-shrink: 0;
}

.quote-box {
  display: grid;
  grid-template-columns: 1fr auto;
  align-items: center;
  gap: 4px 6px;
  padding: 7px 10px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-elevated);
}

.quote-toggle {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  color: var(--text-secondary);
  font-size: 11.5px;
  text-align: left;
}

.quote-label {
  font-weight: 500;
}

.quote-remove {
  width: 20px;
  height: 20px;
}

.quote-text {
  grid-column: 1 / -1;
  margin: 0;
  font-size: 11.5px;
  line-height: 1.5;
  color: var(--text-secondary);
  word-break: break-word;
}

.composer-row {
  display: flex;
  align-items: flex-end;
  gap: 8px;
}

.composer-input {
  flex: 1;
  min-width: 0;
  min-height: 54px;
  max-height: 132px;
  padding: 8px 10px;
  border-radius: var(--radius-md);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-elevated);
  color: var(--text-primary);
  font-family: var(--font-ui);
  font-size: 12.5px;
  line-height: 1.5;
  resize: vertical;
  transition: border-color var(--transition-fast), box-shadow var(--transition-fast);
}

.composer-input:focus {
  outline: none;
  border-color: var(--accent);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.composer-input:disabled {
  opacity: 0.6;
}

.send-btn {
  height: 32px;
  padding: 0 13px;
  border-radius: var(--radius-pill);
  flex-shrink: 0;
}

/* iOS Segmented Control 模式切换 */
.mode-tabs {
  display: grid;
  grid-template-columns: repeat(2, 1fr);
  gap: 2px;
  margin: 10px 14px 4px;
  padding: 3px;
  border-radius: var(--radius-pill);
  background-color: var(--bg-surface);
  flex-shrink: 0;
}

.mode-tab {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 28px;
  border-radius: var(--radius-pill);
  font-size: 12px;
  color: var(--text-secondary);
  transition:
    color var(--transition-fast),
    background-color var(--transition-fast),
    box-shadow var(--transition-fast);
}

.mode-tab:hover {
  color: var(--text-primary);
}

.mode-tab.is-active {
  color: var(--text-primary);
  font-weight: 600;
  background-color: var(--bg-elevated);
  box-shadow: var(--shadow-segment);
}

.recap-pane {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.recap-toolbar {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 8px 14px 10px;
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.recap-status {
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.recap-progress {
  font-size: 12px;
  font-weight: 600;
  color: var(--text-primary);
}

.recap-time {
  font-size: 11px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.recap-delta-hint {
  margin: 0;
  font-size: 11.5px;
  line-height: 1.5;
  color: var(--text-secondary);
}

.recap-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}

.recap-action-btn {
  height: 28px;
  padding: 0 12px;
  border-radius: var(--radius-pill);
  font-size: 12px;
}

.recap-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  padding: 12px 14px 18px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.recap-loading-card {
  padding: 11px 13px;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-md);
  background-color: var(--bg-elevated);
  font-size: 12px;
  line-height: 1.55;
  color: var(--text-secondary);
}

.recap-card {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px 14px;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-md);
  background-color: var(--bg-elevated);
  box-shadow: var(--shadow-subtle);
  user-select: text;
}

.recap-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  user-select: none;
}

.recap-card-title {
  margin: 0;
  font-size: 12px;
  font-weight: 600;
  color: var(--text-secondary);
  letter-spacing: 0.02em;
}

.recap-summary-text {
  font-size: 12.5px;
  line-height: 1.72;
  color: var(--text-primary);
  white-space: pre-wrap;
  word-break: break-word;
}

.character-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.character-card {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 9px 11px;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  background-color: var(--bg-page);
}

.character-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 6px;
}

.character-name {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
}

.character-role {
  font-size: 11px;
  font-weight: 500;
  padding: 1px 8px;
  border-radius: var(--radius-pill);
  background-color: var(--accent-soft);
  color: var(--accent);
}

.character-field {
  margin: 0;
  font-size: 12px;
  line-height: 1.55;
  color: var(--text-primary);
  word-break: break-word;
}

.character-field-key {
  color: var(--text-secondary);
}

.recap-fallback-note {
  margin: 0;
  font-size: 11.5px;
  line-height: 1.5;
  color: var(--text-muted);
}
</style>
