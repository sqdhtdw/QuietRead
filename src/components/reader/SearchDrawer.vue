<script setup lang="ts">
import { nextTick, ref, watch } from "vue";
import { Search } from "lucide-vue-next";
import { formatApiError } from "@/api/client";
import { cancelBookSearch, searchBook } from "@/api/reader";
import DrawerShell from "@/components/layout/DrawerShell.vue";
import type { SearchMatch } from "@/types";

const props = defineProps<{
  open: boolean;
  bookId: string | null;
  initialKeyword?: string;
  searchTriggerToken?: number;
}>();

const emit = defineEmits<{
  close: [];
  jump: [chapterIndex: number, snippet: string];
}>();

const inputRef = ref<HTMLInputElement | null>(null);
const keyword = ref("");
const isRegex = ref(false);
const caseSensitive = ref(false);
const searching = ref(false);
const searched = ref(false);
const truncated = ref(false);
const elapsedMs = ref(0);
const errorText = ref<string | null>(null);
const matches = ref<SearchMatch[]>([]);

watch(
  () => props.open,
  async (isOpen) => {
    if (isOpen) {
      await nextTick();
      inputRef.value?.focus();
      inputRef.value?.select();
    }
  },
);

watch(
  () => props.searchTriggerToken,
  async (token) => {
    if (!token) return;
    const kw = (props.initialKeyword ?? "").trim();
    if (!kw) return;
    keyword.value = kw;
    isRegex.value = false;
    await nextTick();
    void runSearch();
  },
);

watch(
  () => props.bookId,
  () => {
    matches.value = [];
    searched.value = false;
    truncated.value = false;
    errorText.value = null;
  },
);

/** 严格按 Unicode 标量值（Array.from）切分，避免 UTF-16 代理对错位并杜绝 v-html XSS */
function splitHighlight(match: SearchMatch): { before: string; hit: string; after: string } {
  const chars = Array.from(match.snippet);
  const start = Math.max(0, Math.min(match.highlightStart, chars.length));
  const end = Math.max(start, Math.min(match.highlightEnd, chars.length));
  return {
    before: chars.slice(0, start).join(""),
    hit: chars.slice(start, end).join(""),
    after: chars.slice(end).join(""),
  };
}

function cleanSnippetForAnchor(match: SearchMatch): string {
  return match.snippet.replace(/^…|…$/g, "").trim();
}

async function runSearch() {
  if (!props.bookId) return;
  const kw = keyword.value.trim();
  if (!kw) {
    matches.value = [];
    searched.value = false;
    truncated.value = false;
    errorText.value = null;
    await cancelBookSearch();
    return;
  }

  searching.value = true;
  errorText.value = null;
  try {
    const res = await searchBook({
      bookId: props.bookId,
      keyword: kw,
      isRegex: isRegex.value,
      caseSensitive: caseSensitive.value,
      limit: 200,
    });
    if (res.cancelled) return;
    matches.value = res.matches;
    truncated.value = res.truncated;
    elapsedMs.value = res.elapsedMs;
    searched.value = true;
  } catch (err) {
    errorText.value = formatApiError(err, "检索失败");
    matches.value = [];
    searched.value = false;
  } finally {
    searching.value = false;
  }
}
</script>

<template>
  <DrawerShell :open="open" title="书内搜索" side="right" :width="348" @close="emit('close')">
    <form class="search-form" @submit.prevent="runSearch">
      <div class="search-row">
        <Search :size="13" :stroke-width="1.6" class="field-icon" />
        <input
          ref="inputRef"
          v-model="keyword"
          type="text"
          class="search-input"
          placeholder="输入关键词后回车检索"
          aria-label="书内关键词"
        />
        <button type="submit" class="btn btn-primary go-btn" :disabled="searching">
          {{ searching ? "…" : "搜索" }}
        </button>
      </div>
      <div class="search-opts">
        <label class="opt-label">
          <input v-model="isRegex" type="checkbox" />
          <span>正则</span>
        </label>
        <label class="opt-label">
          <input v-model="caseSensitive" type="checkbox" />
          <span>区分大小写</span>
        </label>
        <span v-if="searched" class="opt-summary">
          {{ truncated ? "仅显示前 200 条" : `共 ${matches.length} 条` }} · {{ elapsedMs }}ms
        </span>
      </div>
    </form>

    <div v-if="errorText" class="search-msg is-error">{{ errorText }}</div>
    <div v-else-if="searching" class="search-msg">正在全文检索…</div>
    <div v-else-if="searched && matches.length === 0" class="search-msg">未找到匹配内容</div>
    <div v-else-if="!searched" class="search-msg">最多返回前 200 条带上下文的结果</div>

    <div v-else class="result-list">
      <button
        v-for="(item, idx) in matches"
        :key="`${item.chapterIndex}-${item.matchIndexInChapter}-${idx}`"
        type="button"
        class="result-item"
        @click="emit('jump', item.chapterIndex, cleanSnippetForAnchor(item))"
      >
        <div class="result-chapter text-ellipsis">{{ item.chapterTitle }}</div>
        <div class="result-snippet">
          <span>{{ splitHighlight(item).before }}</span>
          <mark class="result-mark">{{ splitHighlight(item).hit }}</mark>
          <span>{{ splitHighlight(item).after }}</span>
        </div>
      </button>
    </div>
  </DrawerShell>
</template>

<style scoped>
.search-form {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px;
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.search-row {
  position: relative;
  display: flex;
  align-items: center;
  gap: 6px;
}

.field-icon {
  position: absolute;
  left: 9px;
  color: var(--text-muted);
  pointer-events: none;
}

.search-input {
  flex: 1;
  min-width: 0;
  height: 30px;
  padding: 0 8px 0 28px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  font-size: 12.5px;
  color: var(--text-primary);
}

.go-btn {
  height: 30px;
  padding: 0 11px;
  font-size: 12.5px;
  flex-shrink: 0;
}

.search-opts {
  display: flex;
  align-items: center;
  gap: 12px;
  font-size: 12px;
  color: var(--text-secondary);
}

.opt-label {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  cursor: pointer;
}

.opt-summary {
  margin-left: auto;
  font-size: 11px;
  color: var(--text-muted);
}

.search-msg {
  padding: 32px 16px;
  text-align: center;
  font-size: 12.5px;
  color: var(--text-muted);
}

.search-msg.is-error {
  color: var(--danger);
}

.result-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
}

.result-item {
  display: flex;
  flex-direction: column;
  gap: 4px;
  width: 100%;
  padding: 11px 14px;
  border-bottom: 1px solid var(--border-subtle);
  text-align: left;
}

.result-item:hover {
  background-color: var(--bg-hover);
}

.result-chapter {
  font-size: 11.5px;
  color: var(--text-muted);
}

.result-snippet {
  font-size: 12.5px;
  line-height: 1.55;
  color: var(--text-primary);
  word-break: break-word;
}

.result-mark {
  background-color: var(--mark-bg);
  color: var(--mark-text);
  padding: 0 1px;
  border-radius: 2px;
}
</style>
