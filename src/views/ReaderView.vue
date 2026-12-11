<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import AppearanceDrawer from "@/components/reader/AppearanceDrawer.vue";
import BookmarkDrawer from "@/components/reader/BookmarkDrawer.vue";
import ImageLightbox from "@/components/reader/ImageLightbox.vue";
import ReaderCanvas from "@/components/reader/ReaderCanvas.vue";
import ReaderStatusBar from "@/components/reader/ReaderStatusBar.vue";
import ReaderTopBar from "@/components/reader/ReaderTopBar.vue";
import SearchDrawer from "@/components/reader/SearchDrawer.vue";
import TocDrawer from "@/components/reader/TocDrawer.vue";
import { useReaderShortcuts } from "@/composables/useReaderShortcuts";
import { useScrollProgress } from "@/composables/useScrollProgress";
import { readerStore } from "@/stores/reader";
import { settingsStore } from "@/stores/settings";
import type { BookmarkItem } from "@/types";

const emit = defineEmits<{
  back: [];
}>();

const r = readerStore.state;
const canvasRef = ref<InstanceType<typeof ReaderCanvas> | null>(null);
const scrollContainerRef = ref<HTMLElement | null>(null);

const scrollTracker = useScrollProgress({
  containerRef: scrollContainerRef,
  debounceMs: 500,
  onLiveChange: (snap) => {
    readerStore.updateLiveScroll(snap.scrollRatio);
  },
  onCommit: (snap) => {
    void readerStore.persistProgress(snap.scrollRatio, snap.anchorSnippet);
  },
});

const totalChapters = computed(() => r.book?.summary.totalChapters ?? 0);
const hasPrev = computed(() => r.chapterIndex > 0);
const hasNext = computed(() => totalChapters.value > 0 && r.chapterIndex + 1 < totalChapters.value);
const currentChapterTitle = computed(
  () => r.chapter?.title ?? r.chapters[r.chapterIndex]?.title ?? "",
);

watch(
  () => r.restoreRequest?.token,
  async () => {
    const req = r.restoreRequest;
    if (!req) return;
    await nextTick();
    window.requestAnimationFrame(() => {
      scrollTracker.restorePosition({
        anchorId: req.anchorId,
        anchorSnippet: req.anchorSnippet,
        scrollRatio: req.scrollRatio,
      });
    });
  },
);

function handleCanvasMounted(el: HTMLElement) {
  scrollContainerRef.value = el;
  scrollTracker.attach(el);
  if (r.restoreRequest) {
    const req = r.restoreRequest;
    window.requestAnimationFrame(() => {
      scrollTracker.restorePosition({
        anchorId: req.anchorId,
        anchorSnippet: req.anchorSnippet,
        scrollRatio: req.scrollRatio,
      });
    });
  }
}

function handleCanvasUnmounted(el: HTMLElement | null) {
  scrollTracker.flush();
  scrollTracker.detach(el);
  scrollContainerRef.value = null;
}

async function handleSwitchChapter(
  index: number,
  options?: { scrollRatio?: number; anchorSnippet?: string; anchorId?: string | null },
) {
  scrollTracker.cancelPending();
  await readerStore.goToChapter(index, options);
}

function handlePrevChapter() {
  if (!hasPrev.value) return;
  void handleSwitchChapter(r.chapterIndex - 1, { scrollRatio: 0, anchorId: null });
}

function handleNextChapter() {
  if (!hasNext.value) return;
  void handleSwitchChapter(r.chapterIndex + 1, { scrollRatio: 0, anchorId: null });
}

function handleSelectToc(chapterIndex: number) {
  readerStore.closeDrawer();
  void handleSwitchChapter(chapterIndex, { scrollRatio: 0 });
}

function handleJumpSearch(chapterIndex: number, snippet: string) {
  void handleSwitchChapter(chapterIndex, {
    scrollRatio: 0,
    anchorSnippet: snippet,
    anchorId: null,
  });
}

function handleJumpBookmark(item: BookmarkItem) {
  readerStore.closeDrawer();
  void handleSwitchChapter(item.chapterIndex, {
    scrollRatio: item.scrollRatio,
    anchorSnippet: item.excerpt,
    anchorId: null,
  });
}

function handleAddBookmark() {
  const snap = scrollTracker.captureSnapshot();
  void readerStore.addBookmarkAt(snap.scrollRatio, snap.anchorSnippet);
}

async function handleTogglePin() {
  const next = !settingsStore.state.data.alwaysOnTop;
  await settingsStore.patch({ alwaysOnTop: next });
}

async function handleToggleFullscreen() {
  try {
    const win = getCurrentWindow();
    const isFull = await win.isFullscreen();
    await win.setFullscreen(!isFull);
  } catch {
    // 忽略非 Tauri 环境
  }
}

async function handleEscape() {
  if (r.lightboxSrc) {
    r.lightboxSrc = null;
    return;
  }
  if (r.activeDrawer) {
    readerStore.closeDrawer();
    return;
  }
  try {
    const win = getCurrentWindow();
    if (await win.isFullscreen()) {
      await win.setFullscreen(false);
    }
  } catch {
    // 忽略非 Tauri 环境
  }
}

async function handleBack() {
  const snap = scrollTracker.captureSnapshot();
  scrollTracker.cancelPending();
  await readerStore.persistProgress(snap.scrollRatio, snap.anchorSnippet);
  emit("back");
}

function handleWindowBlur() {
  scrollTracker.flush();
}

useReaderShortcuts({
  onPrevChapter: handlePrevChapter,
  onNextChapter: handleNextChapter,
  onPageDown: () => canvasRef.value?.pageBy(1),
  onPageUp: () => canvasRef.value?.pageBy(-1),
  onToggleToc: () => readerStore.toggleDrawer("toc"),
  onOpenSearch: () => {
    r.activeDrawer = "search";
  },
  onToggleAppearance: () => readerStore.toggleDrawer("appearance"),
  onAddBookmark: handleAddBookmark,
  onToggleFullscreen: () => {
    void handleToggleFullscreen();
  },
  onEscape: () => {
    void handleEscape();
  },
});

onMounted(() => {
  window.addEventListener("blur", handleWindowBlur);
  window.addEventListener("beforeunload", handleWindowBlur);
});

onBeforeUnmount(() => {
  window.removeEventListener("blur", handleWindowBlur);
  window.removeEventListener("beforeunload", handleWindowBlur);
  scrollTracker.flush();
});
</script>

<template>
  <div class="reader-page">
    <ReaderTopBar
      :book-title="r.book?.summary.title ?? 'QuietRead'"
      :chapter-title="currentChapterTitle"
      :active-drawer="r.activeDrawer"
      :always-on-top="settingsStore.state.data.alwaysOnTop"
      @back="handleBack"
      @toggle-drawer="readerStore.toggleDrawer"
      @toggle-pin="handleTogglePin"
    />

    <ReaderCanvas
      ref="canvasRef"
      :chapter="r.chapter"
      :loading="r.loading || r.chapterLoading"
      :error="r.error"
      :has-prev="hasPrev"
      :has-next="hasNext"
      @mounted="handleCanvasMounted"
      @unmounted="handleCanvasUnmounted"
      @prev-chapter="handlePrevChapter"
      @next-chapter="handleNextChapter"
      @epub-link="
        (href) => {
          scrollTracker.flush();
          void readerStore.followEpubHref(href);
        }
      "
      @preview-image="(src) => (r.lightboxSrc = src)"
      @retry="
        () => {
          if (r.book) void readerStore.goToChapter(r.chapterIndex, { scrollRatio: r.scrollRatio });
        }
      "
    />

    <ReaderStatusBar
      :chapter-index="r.chapterIndex"
      :total-chapters="totalChapters"
      :read-percent="r.readPercent"
      :has-prev="hasPrev"
      :has-next="hasNext"
      @prev-chapter="handlePrevChapter"
      @next-chapter="handleNextChapter"
    />

    <TocDrawer
      :open="r.activeDrawer === 'toc'"
      :chapters="r.chapters"
      :current-index="r.chapterIndex"
      @close="readerStore.closeDrawer()"
      @select="handleSelectToc"
    />

    <BookmarkDrawer
      :open="r.activeDrawer === 'bookmark'"
      :bookmarks="r.bookmarks"
      @close="readerStore.closeDrawer()"
      @add="handleAddBookmark"
      @jump="handleJumpBookmark"
      @remove="readerStore.removeBookmark"
    />

    <SearchDrawer
      :open="r.activeDrawer === 'search'"
      :book-id="r.book?.summary.id ?? null"
      @close="readerStore.closeDrawer()"
      @jump="handleJumpSearch"
    />

    <AppearanceDrawer
      :open="r.activeDrawer === 'appearance'"
      @close="readerStore.closeDrawer()"
      @zh-change="void readerStore.reloadForZhConvert()"
    />

    <ImageLightbox :src="r.lightboxSrc" @close="r.lightboxSrc = null" />
  </div>
</template>

<style scoped>
.reader-page {
  display: flex;
  flex-direction: column;
  width: 100%;
  height: 100%;
  min-height: 0;
  background-color: var(--bg-page);
}
</style>
