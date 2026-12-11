<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { ChevronLeft, ChevronRight } from "lucide-vue-next";
import type { ChapterContent } from "@/types";

const props = defineProps<{
  chapter: ChapterContent | null;
  loading: boolean;
  error: string | null;
  hasPrev: boolean;
  hasNext: boolean;
  scrollbarHidden?: boolean;
}>();

const emit = defineEmits<{
  mounted: [el: HTMLElement];
  unmounted: [el: HTMLElement | null];
  prevChapter: [];
  nextChapter: [];
  epubLink: [href: string];
  previewImage: [src: string];
  centerClick: [];
  retry: [];
}>();

const scrollEl = ref<HTMLElement | null>(null);

function handleContentClick(event: MouseEvent) {
  const target = event.target;
  if (!(target instanceof HTMLElement)) return;

  if (target.tagName === "IMG") {
    const src = (target as HTMLImageElement).src;
    if (src) {
      emit("previewImage", src);
    }
    return;
  }

  const anchor = target.closest<HTMLElement>("a[data-epub-href]");
  if (anchor) {
    event.preventDefault();
    const href = anchor.getAttribute("data-epub-href");
    if (href) {
      emit("epubLink", href);
    }
    return;
  }

  if (target.closest("button, a, input, textarea, select")) {
    return;
  }

  const selection = window.getSelection();
  if (selection && selection.toString().trim().length > 0) {
    return;
  }

  if (event.clientY > 48) {
    emit("centerClick");
  }
}

function pageBy(direction: 1 | -1) {
  const el = scrollEl.value;
  if (!el) return;
  const step = Math.max(120, Math.round(el.clientHeight * 0.88));
  if (direction > 0 && el.scrollTop + el.clientHeight >= el.scrollHeight - 2) {
    if (props.hasNext) emit("nextChapter");
    return;
  }
  if (direction < 0 && el.scrollTop <= 2) {
    if (props.hasPrev) emit("prevChapter");
    return;
  }
  el.scrollBy({ top: direction * step, behavior: "smooth" });
}

function handleScrollBackdropClick(event: MouseEvent) {
  if (event.target === scrollEl.value && event.clientY > 48) {
    emit("centerClick");
  }
}

defineExpose({
  scrollEl,
  pageBy,
});

onMounted(() => {
  if (scrollEl.value) {
    emit("mounted", scrollEl.value);
  }
});

onBeforeUnmount(() => {
  emit("unmounted", scrollEl.value);
});
</script>

<template>
  <main
    ref="scrollEl"
    class="reader-scroll"
    :class="{ 'is-scrollbar-hidden': scrollbarHidden }"
    @click="handleScrollBackdropClick"
  >
    <div v-if="loading && !chapter" class="reader-state">正在加载章节…</div>

    <div v-else-if="error && !chapter" class="reader-state">
      <p class="state-text">{{ error }}</p>
      <button type="button" class="btn" @click="emit('retry')">重新加载</button>
    </div>

    <article
      v-else-if="chapter"
      class="reader-article"
      :class="{ 'is-fading': loading }"
      @click="handleContentClick"
    >
      <!-- TXT 单章段落渲染 -->
      <template v-if="chapter.format === 'txt'">
        <h1 class="chapter-heading">{{ chapter.title }}</h1>
        <div class="txt-body">
          <p v-for="(para, idx) in chapter.paragraphs ?? []" :key="idx" class="txt-paragraph">
            {{ para }}
          </p>
        </div>
      </template>

      <!-- EPUB 经 Rust 白名单净化的安全 HTML 片段 -->
      <div v-else class="epub-body" v-html="chapter.html ?? ''" />

      <nav class="chapter-nav" aria-label="章节翻页">
        <button
          type="button"
          class="chapter-nav-btn"
          :disabled="!hasPrev"
          @click="emit('prevChapter')"
        >
          <ChevronLeft :size="15" :stroke-width="1.6" />
          <span>上一章</span>
        </button>
        <button
          type="button"
          class="chapter-nav-btn"
          :disabled="!hasNext"
          @click="emit('nextChapter')"
        >
          <span>下一章</span>
          <ChevronRight :size="15" :stroke-width="1.6" />
        </button>
      </nav>
    </article>

    <div v-else class="reader-state">暂无可阅读章节</div>
  </main>
</template>

<style scoped>
/* 高刷流畅度红线：滚动容器严禁 backdrop-filter、filter blur 与重阴影 */
.reader-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  scrollbar-gutter: stable;
  background-color: var(--bg-page);
  contain: layout style paint;
}

/* 固定 6px 占位并禁用标准 scrollbar-color（避免 Chromium/WebView2 回退 17px 原生轨道引起正文水平晃动） */
.reader-scroll::-webkit-scrollbar {
  width: 6px;
  height: 6px;
  background: transparent;
}

.reader-scroll::-webkit-scrollbar-track {
  background: transparent;
}

.reader-scroll::-webkit-scrollbar-thumb {
  background-color: var(--scrollbar-thumb);
  border-radius: 3px;
}

.reader-scroll::-webkit-scrollbar-thumb:hover {
  background-color: var(--scrollbar-thumb-hover);
}

.reader-scroll.is-scrollbar-hidden::-webkit-scrollbar-thumb,
.reader-scroll.is-scrollbar-hidden::-webkit-scrollbar-thumb:hover {
  background-color: transparent;
}

.reader-article {
  max-width: calc(var(--reader-content-width) + var(--reader-page-padding-x) * 2);
  margin: 0 auto;
  padding: calc(var(--titlebar-height) + 38px) var(--reader-page-padding-x) 84px;
  font-family: var(--reader-font-family);
  font-size: var(--reader-font-size);
  font-weight: var(--reader-font-weight);
  line-height: var(--reader-line-height);
  color: var(--text-primary);
  user-select: text;
  transition: opacity 120ms ease;
}

.reader-article :deep(.is-tts-speaking) {
  background-color: var(--mark-bg);
  color: var(--mark-text);
  border-radius: 3px;
}

.reader-article.is-fading {
  opacity: 0.55;
}

.chapter-heading {
  margin: 0 0 32px;
  font-size: 1.38em;
  font-weight: 600;
  line-height: 1.4;
  letter-spacing: 0.02em;
  color: var(--text-primary);
}

.txt-paragraph {
  margin: 0 0 var(--reader-paragraph-spacing);
  text-indent: var(--reader-first-line-indent);
  text-align: justify;
  word-break: break-word;
  overflow-wrap: anywhere;
}

.epub-body :deep(h1),
.epub-body :deep(h2),
.epub-body :deep(h3),
.epub-body :deep(h4) {
  margin: 1.4em 0 0.8em;
  line-height: 1.4;
  font-weight: 600;
  color: var(--text-primary);
  text-indent: 0;
}

.epub-body :deep(h1) {
  margin-top: 0;
  font-size: 1.38em;
}

.epub-body :deep(h2) {
  font-size: 1.22em;
}

.epub-body :deep(h3) {
  font-size: 1.08em;
}

.epub-body :deep(p) {
  margin: 0 0 var(--reader-paragraph-spacing);
  text-indent: var(--reader-first-line-indent);
  text-align: justify;
  word-break: break-word;
  overflow-wrap: anywhere;
}

.epub-body :deep(blockquote) {
  margin: 1em 0;
  padding: 2px 0 2px 16px;
  border-left: 2px solid var(--border-strong);
  color: var(--text-secondary);
}

.epub-body :deep(blockquote p) {
  text-indent: 0;
}

.epub-body :deep(img) {
  display: block;
  max-width: 100%;
  max-height: 78vh;
  width: auto;
  height: auto;
  margin: 22px auto;
  cursor: zoom-in;
}

.epub-body :deep(figure) {
  margin: 22px 0;
  text-align: center;
}

.epub-body :deep(figcaption) {
  margin-top: 8px;
  font-size: 0.82em;
  color: var(--text-secondary);
  text-indent: 0;
}

.epub-body :deep(a[data-epub-href]) {
  color: var(--accent);
  text-decoration: underline;
  text-underline-offset: 3px;
  cursor: pointer;
}

.epub-body :deep(hr) {
  border: none;
  border-top: 1px solid var(--border-subtle);
  margin: 28px auto;
  width: 48%;
}

.epub-body :deep(pre),
.epub-body :deep(code) {
  font-family: Consolas, "Cascadia Mono", monospace;
  font-size: 0.88em;
  background-color: var(--bg-surface);
}

.epub-body :deep(pre) {
  padding: 12px 14px;
  overflow-x: auto;
  border-radius: var(--radius-sm);
}

.epub-body :deep(table) {
  width: 100%;
  border-collapse: collapse;
  margin: 18px 0;
  font-size: 0.9em;
}

.epub-body :deep(th),
.epub-body :deep(td) {
  border: 1px solid var(--border-subtle);
  padding: 6px 10px;
  text-align: left;
}

.chapter-nav {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  margin-top: 56px;
  padding-top: 24px;
  border-top: 1px solid var(--border-subtle);
  font-family: var(--font-ui);
  font-size: 13px;
  user-select: none;
}

.chapter-nav-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 36px;
  padding: 0 18px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  color: var(--text-primary);
  transition: background-color var(--transition-fast), border-color var(--transition-fast);
}

.chapter-nav-btn:hover:not(:disabled) {
  background-color: var(--bg-hover);
  border-color: var(--border-strong);
}

.chapter-nav-btn:disabled {
  color: var(--text-muted);
  opacity: 0.45;
  cursor: not-allowed;
}

.reader-state {
  height: 100%;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 12px;
  font-size: 13.5px;
  color: var(--text-secondary);
}

.state-text {
  margin: 0;
}
</style>
