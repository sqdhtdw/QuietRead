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
import TtsControlBar from "@/components/reader/TtsControlBar.vue";
import PurifyRuleDrawer from "@/components/settings/PurifyRuleDrawer.vue";
import { useReaderShortcuts } from "@/composables/useReaderShortcuts";
import { useScrollProgress } from "@/composables/useScrollProgress";
import { useTts } from "@/composables/useTts";
import { readerStore } from "@/stores/reader";
import { settingsStore } from "@/stores/settings";
import type { BookmarkItem } from "@/types";

const TOP_TRIGGER_HEIGHT = 48;
const SCROLLBAR_TRIGGER_WIDTH = 22;
const IDLE_HIDE_MS = 2000;
const LEAVE_TOP_HIDE_MS = 320;

const emit = defineEmits<{
  back: [];
}>();

const r = readerStore.state;
const canvasRef = ref<InstanceType<typeof ReaderCanvas> | null>(null);
const scrollContainerRef = ref<HTMLElement | null>(null);

const topBarRevealed = ref(true);
const scrollbarRevealed = ref(false);
let pointerInTopZone = false;
let pointerInScrollbarZone = false;
let hideTimer: number | null = null;
let scrollbarTimer: number | null = null;

const chromePinnedOpen = computed(
  () => r.activeDrawer !== null || r.lightboxSrc !== null || !r.chapter,
);
const isTopBarVisible = computed(() => chromePinnedOpen.value || topBarRevealed.value);
const isScrollbarHidden = computed(
  () => !chromePinnedOpen.value && !topBarRevealed.value && !scrollbarRevealed.value,
);

function clearHideTimer() {
  if (hideTimer !== null) {
    window.clearTimeout(hideTimer);
    hideTimer = null;
  }
}

function clearScrollbarTimer() {
  if (scrollbarTimer !== null) {
    window.clearTimeout(scrollbarTimer);
    scrollbarTimer = null;
  }
}

function scheduleHideTopBar(delayMs = IDLE_HIDE_MS) {
  clearHideTimer();
  if (chromePinnedOpen.value || pointerInTopZone) return;
  hideTimer = window.setTimeout(() => {
    hideTimer = null;
    if (!chromePinnedOpen.value && !pointerInTopZone) {
      topBarRevealed.value = false;
    }
  }, delayMs);
}

function handlePointerMove(event: MouseEvent) {
  if (chromePinnedOpen.value) return;
  if (
    event.clientX < 0 ||
    event.clientY < 0 ||
    event.clientX >= window.innerWidth ||
    event.clientY >= window.innerHeight
  ) {
    return;
  }

  const inTop = event.clientY <= TOP_TRIGGER_HEIGHT;
  if (inTop) {
    pointerInTopZone = true;
    clearHideTimer();
    if (!topBarRevealed.value) {
      topBarRevealed.value = true;
    }
  } else if (pointerInTopZone) {
    pointerInTopZone = false;
    scheduleHideTopBar(LEAVE_TOP_HIDE_MS);
  } else if (topBarRevealed.value) {
    scheduleHideTopBar(IDLE_HIDE_MS);
  }

  const nearRight = window.innerWidth - event.clientX <= SCROLLBAR_TRIGGER_WIDTH;
  if (nearRight) {
    pointerInScrollbarZone = true;
    clearScrollbarTimer();
    scrollbarRevealed.value = true;
  } else if (pointerInScrollbarZone) {
    pointerInScrollbarZone = false;
    clearScrollbarTimer();
    scrollbarTimer = window.setTimeout(() => {
      scrollbarTimer = null;
      if (!pointerInScrollbarZone) {
        scrollbarRevealed.value = false;
      }
    }, 1200);
  }
}

function handleDocumentMouseLeave() {
  pointerInTopZone = false;
  pointerInScrollbarZone = false;
  clearHideTimer();
  clearScrollbarTimer();
  if (!chromePinnedOpen.value) {
    topBarRevealed.value = false;
    scrollbarRevealed.value = false;
  }
}

function handleCenterClick() {
  if (chromePinnedOpen.value) return;
  if (topBarRevealed.value) {
    clearHideTimer();
    topBarRevealed.value = false;
  } else {
    topBarRevealed.value = true;
    scheduleHideTopBar(IDLE_HIDE_MS);
  }
}

watch(chromePinnedOpen, (pinned) => {
  if (pinned) {
    clearHideTimer();
    topBarRevealed.value = true;
  } else {
    scheduleHideTopBar(IDLE_HIDE_MS);
  }
});

let autoSpeakNextChapter = false;
let ttsResumeRafId: number | null = null;

function cancelTtsResumeRaf() {
  if (ttsResumeRafId !== null) {
    window.cancelAnimationFrame(ttsResumeRafId);
    ttsResumeRafId = null;
  }
}

const tts = useTts({
  getContainer: () => scrollContainerRef.value,
  onChapterEnded: async () => {
    if (!hasNext.value) return false;
    autoSpeakNextChapter = true;
    await handleSwitchChapter(r.chapterIndex + 1, { scrollRatio: 0, anchorId: null });
    return true;
  },
});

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

// 章节内容切换或重新渲染后衔接自动连播
watch(
  () => r.chapter,
  async (chapter) => {
    cancelTtsResumeRaf();
    if (!chapter) return;
    if (autoSpeakNextChapter) {
      autoSpeakNextChapter = false;
      await nextTick();
      ttsResumeRafId = window.requestAnimationFrame(() => {
        ttsResumeRafId = null;
        if (tts.visible.value) {
          tts.startFromBeginning();
        }
      });
    } else if (tts.visible.value) {
      tts.stop(false);
    }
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
  const wasPlaying = tts.isPlaying.value;
  if (wasPlaying && !autoSpeakNextChapter) {
    autoSpeakNextChapter = true;
    tts.stop(false);
  }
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

async function handlePurifyApplied() {
  autoSpeakNextChapter = false;
  if (tts.visible.value) {
    tts.stop(false);
  }
  scrollTracker.cancelPending();
  await readerStore.reloadCurrentBook();
}

function handleToggleDrawer(drawer: Parameters<typeof readerStore.toggleDrawer>[0]) {
  if (drawer === "purify" && r.activeDrawer !== "purify") {
    scrollTracker.flush();
  }
  readerStore.toggleDrawer(drawer);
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
  autoSpeakNextChapter = false;
  cancelTtsResumeRaf();
  tts.stop(true);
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
  window.addEventListener("mousemove", handlePointerMove, { passive: true });
  document.documentElement.addEventListener("mouseleave", handleDocumentMouseLeave);
  window.addEventListener("blur", handleWindowBlur);
  window.addEventListener("beforeunload", handleWindowBlur);
  scheduleHideTopBar(IDLE_HIDE_MS);
});

onBeforeUnmount(() => {
  clearHideTimer();
  clearScrollbarTimer();
  cancelTtsResumeRaf();
  window.removeEventListener("mousemove", handlePointerMove);
  document.documentElement.removeEventListener("mouseleave", handleDocumentMouseLeave);
  window.removeEventListener("blur", handleWindowBlur);
  window.removeEventListener("beforeunload", handleWindowBlur);
  scrollTracker.flush();
});
</script>

<template>
  <div class="reader-page">
    <div class="reader-top-drag-region" data-tauri-drag-region aria-hidden="true" />

    <div class="reader-topbar-wrap" :class="{ 'is-hidden': !isTopBarVisible }">
      <ReaderTopBar
        :book-title="r.book?.summary.title ?? 'QuietRead'"
        :chapter-title="currentChapterTitle"
        :active-drawer="r.activeDrawer"
        :always-on-top="settingsStore.state.data.alwaysOnTop"
        :tts-active="tts.visible.value"
        @back="handleBack"
        @toggle-drawer="handleToggleDrawer"
        @toggle-pin="handleTogglePin"
        @toggle-tts="tts.togglePanel()"
      />
    </div>

    <ReaderCanvas
      ref="canvasRef"
      :chapter="r.chapter"
      :loading="r.loading || r.chapterLoading"
      :error="r.error"
      :has-prev="hasPrev"
      :has-next="hasNext"
      :scrollbar-hidden="isScrollbarHidden"
      @mounted="handleCanvasMounted"
      @unmounted="handleCanvasUnmounted"
      @prev-chapter="handlePrevChapter"
      @next-chapter="handleNextChapter"
      @center-click="handleCenterClick"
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

    <TtsControlBar
      :visible="tts.visible.value"
      :is-playing="tts.isPlaying.value"
      :rate="tts.rate.value"
      :voice-u-r-i="tts.selectedVoiceURI.value"
      :voices="tts.voices.value"
      :current-index="tts.currentIndex.value"
      :total-segments="tts.totalSegments.value"
      @toggle-play="tts.togglePlayPause()"
      @prev="tts.prevSegment()"
      @next="tts.nextSegment()"
      @change-rate="tts.setRate"
      @change-voice="tts.setVoice"
      @stop="
        () => {
          autoSpeakNextChapter = false;
          tts.stop(true);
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
      @update-note="(id, note) => void readerStore.editBookmarkNote(id, note)"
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

    <PurifyRuleDrawer
      :open="r.activeDrawer === 'purify'"
      :book-id="r.book?.summary.id ?? null"
      :book-title="r.book?.summary.title"
      @close="readerStore.closeDrawer()"
      @applied="void handlePurifyApplied()"
    />

    <ImageLightbox :src="r.lightboxSrc" @close="r.lightboxSrc = null" />
  </div>
</template>

<style scoped>
.reader-page {
  position: relative;
  display: flex;
  flex-direction: column;
  width: 100%;
  height: 100%;
  min-height: 0;
  background-color: var(--bg-page);
}

/* 沉浸隐藏态及顶栏滑出过渡期内保留顶部边缘拖拽热区，层级低于顶栏且不阻断悬停唤出 */
.reader-top-drag-region {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  height: 14px;
  z-index: 20;
  background: transparent;
  user-select: none;
}

/* 仅使用 opacity 与 transform 合成器属性过渡，避免正文跳动与 backdrop-filter 开销 */
.reader-topbar-wrap {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  z-index: 30;
  opacity: 1;
  transform: translateY(0);
  transition: opacity 180ms ease, transform 180ms ease;
  will-change: opacity, transform;
}

.reader-topbar-wrap.is-hidden {
  opacity: 0;
  transform: translateY(-100%);
  pointer-events: none;
}
</style>
