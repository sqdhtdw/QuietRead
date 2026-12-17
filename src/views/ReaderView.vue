<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Code2, Eye, EyeOff, Maximize2 } from "lucide-vue-next";
import { formatApiError } from "@/api/client";
import { applyPurifyRulesToBook, savePurifyRule } from "@/api/purify";
import { setMiniWindowFadeState, setMiniWindowMode } from "@/api/system";
import AppearanceDrawer from "@/components/reader/AppearanceDrawer.vue";
import AutoReadBar from "@/components/reader/AutoReadBar.vue";
import AiAssistantDrawer from "@/components/reader/AiAssistantDrawer.vue";
import BookmarkDrawer from "@/components/reader/BookmarkDrawer.vue";
import EdgeProgressRail from "@/components/reader/EdgeProgressRail.vue";
import ImageLightbox from "@/components/reader/ImageLightbox.vue";
import ReaderCanvas, { type PageStatePayload } from "@/components/reader/ReaderCanvas.vue";
import ReaderStatusBar from "@/components/reader/ReaderStatusBar.vue";
import ReaderTopBar from "@/components/reader/ReaderTopBar.vue";
import SearchDrawer from "@/components/reader/SearchDrawer.vue";
import SelectionToolbar from "@/components/reader/SelectionToolbar.vue";
import TocDrawer from "@/components/reader/TocDrawer.vue";
import TtsControlBar from "@/components/reader/TtsControlBar.vue";
import PurifyRuleDrawer from "@/components/settings/PurifyRuleDrawer.vue";
import SystemSettingsDialog from "@/components/settings/SystemSettingsDialog.vue";
import { useAutoRead } from "@/composables/useAutoRead";
import { useReaderShortcuts } from "@/composables/useReaderShortcuts";
import { useReadingTracker } from "@/composables/useReadingTracker";
import { useScrollProgress, type ScrollSnapshot } from "@/composables/useScrollProgress";
import { useTts } from "@/composables/useTts";
import { readerStore } from "@/stores/reader";
import { settingsStore, syncThemeMetaColor } from "@/stores/settings";
import { toastStore } from "@/stores/toast";
import { updaterStore } from "@/stores/updater";
import type { BookHighlight, BookmarkItem, HighlightColor, PurifyScope, SettingsTabId } from "@/types";
import { escapeRegexLiteral, type SelectionAnchor } from "@/utils/highlights";
import { isIosPlatform } from "@/utils/platform";

const TOP_TRIGGER_HEIGHT = 48;
const MINI_TOP_TRIGGER_HEIGHT = 30;
const SCROLLBAR_TRIGGER_WIDTH = 22;
const IDLE_HIDE_MS = 2000;
const LEAVE_TOP_HIDE_MS = 320;
const SCROLL_SPEED_STEP = 5;
const SCROLL_SPEED_MIN = 15;
const SCROLL_SPEED_MAX = 240;
const FLIP_INTERVAL_MIN = 2;
const FLIP_INTERVAL_MAX = 60;

const emit = defineEmits<{
  back: [];
}>();

const r = readerStore.state;
const s = settingsStore.state;
const canvasRef = ref<InstanceType<typeof ReaderCanvas> | null>(null);
const scrollContainerRef = ref<HTMLElement | null>(null);

const readingMode = computed(() => s.data.readingMode);
const pageTurnMode = computed(() => s.data.pageTurnMode);
const isPaginated = computed(() => pageTurnMode.value !== "scroll");
const layoutKey = computed(
  () =>
    `${s.data.fontFamily}|${s.data.fontSize}|${s.data.fontWeight}|${s.data.lineHeight}|${s.data.paragraphSpacing}|${s.data.firstLineIndent}`,
);
const pageIndex = ref(0);
const totalPages = ref(1);

const topBarRevealed = ref(true);
const scrollbarRevealed = ref(false);
const miniMode = ref(false);
const miniBarRevealed = ref(false);
const miniPointerInside = ref(true);
const miniWindowFocused = ref(typeof document !== "undefined" ? document.hasFocus() : true);
let miniToggleBusy = false;
let miniFadeTimer: number | null = null;
let lastAppliedMiniFade: boolean | null = null;
let pointerInTopZone = false;
let pointerInMiniTop = false;
let pointerInScrollbarZone = false;
let hideTimer: number | null = null;
let miniBarTimer: number | null = null;
let scrollbarTimer: number | null = null;
let pendingSyncBottomRestore = false;
let pagePersistTimer: number | null = null;
let autoReadPatchTimer: number | null = null;
let pendingAutoReadPatch: { autoScrollSpeed?: number; autoFlipIntervalSec?: number } = {};
let lastSnapshot: ScrollSnapshot = { scrollRatio: 0, anchorSnippet: "" };
let lastCenterToggleAt = 0;
let lastImmediateSaveKey = "";
let lastImmediateSaveAt = 0;

function isTouchChromeMode(): boolean {
  if (isIosPlatform()) return true;
  if (typeof window === "undefined") return false;
  return (
    window.innerWidth < 640 ||
    Boolean(window.matchMedia?.("(hover: none), (pointer: coarse)").matches)
  );
}

// 划词工具条与已有高亮浮层状态
const selectionAnchor = ref<SelectionAnchor | null>(null);
const activeHighlightId = ref<string | null>(null);
const highlightRect = ref<DOMRect | null>(null);
const toolbarSticky = ref(false);
const hasTextSelection = ref(false);
const purifyingSelection = ref(false);
const searchKeyword = ref("");
const searchTriggerToken = ref(0);

const currentChapterHighlights = computed(() =>
  r.highlights.filter((item) => item.chapterIndex === r.chapterIndex),
);
const activeHighlight = computed<BookHighlight | null>(() => {
  if (!activeHighlightId.value) return null;
  return r.highlights.find((item) => item.id === activeHighlightId.value) ?? null;
});

const settingsDialogOpen = ref(false);
const settingsInitialTab = ref<SettingsTabId>("general");

function openSettingsAt(tab: SettingsTabId) {
  settingsInitialTab.value = tab;
  settingsDialogOpen.value = true;
}
const aiPendingQuote = ref("");
const aiPendingQuoteToken = ref(0);
const overlayBlocked = computed(
  () =>
    r.activeDrawer !== null ||
    r.lightboxSrc !== null ||
    settingsDialogOpen.value ||
    updaterStore.state.dialogOpen,
);
const chromePinnedOpen = computed(
  () => r.activeDrawer !== null || r.lightboxSrc !== null || settingsDialogOpen.value || !r.chapter,
);
const currentChapterPlainText = computed(() => {
  const chapter = r.chapter;
  if (!chapter) return "";
  if (chapter.paragraphs && chapter.paragraphs.length > 0) {
    return chapter.paragraphs.join("\n\n");
  }
  const epubBody = scrollContainerRef.value?.querySelector<HTMLElement>(".epub-body");
  if (epubBody) {
    return (epubBody.innerText || epubBody.textContent || "").trim();
  }
  if (!chapter.html) return "";
  const parsed = new DOMParser().parseFromString(chapter.html, "text/html");
  return (parsed.body?.textContent || "").replace(/\s+\n/g, "\n").trim();
});
const isTopBarVisible = computed(() => chromePinnedOpen.value || topBarRevealed.value);
const isScrollbarHidden = computed(
  () => !chromePinnedOpen.value && !topBarRevealed.value && !scrollbarRevealed.value,
);
const wheelSwitchDisabled = computed(() => overlayBlocked.value || !r.chapter);

const totalChapters = computed(() => r.book?.summary.totalChapters ?? 0);
const hasPrev = computed(() => r.chapterIndex > 0);
const hasNext = computed(() => totalChapters.value > 0 && r.chapterIndex + 1 < totalChapters.value);
const currentChapterTitle = computed(
  () => r.chapter?.title ?? r.chapters[r.chapterIndex]?.title ?? "",
);

function clearBrowserSelection() {
  try {
    window.getSelection()?.removeAllRanges();
  } catch {
    // 忽略选区清空异常
  }
  hasTextSelection.value = false;
}

function dismissSelectionUi() {
  selectionAnchor.value = null;
  activeHighlightId.value = null;
  highlightRect.value = null;
  toolbarSticky.value = false;
}

function handleSelectionCleared() {
  if (!toolbarSticky.value && !activeHighlightId.value) {
    selectionAnchor.value = null;
  }
}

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

function clearMiniBarTimer() {
  if (miniBarTimer !== null) {
    window.clearTimeout(miniBarTimer);
    miniBarTimer = null;
  }
}

function clearMiniFadeTimer() {
  if (miniFadeTimer !== null) {
    window.clearTimeout(miniFadeTimer);
    miniFadeTimer = null;
  }
}

function applyMiniFadeImmediate(faded: boolean) {
  clearMiniFadeTimer();
  if (lastAppliedMiniFade === faded) return;
  lastAppliedMiniFade = faded;
  void setMiniWindowFadeState(faded).catch(() => {
    // 忽略非 Tauri 环境或切换期异常
  });
}

function syncMiniFadeState(immediate = false) {
  if (!miniMode.value) {
    clearMiniFadeTimer();
    lastAppliedMiniFade = null;
    return;
  }
  const shouldFade =
    s.data.miniAutoFade && !miniPointerInside.value && !miniWindowFocused.value;
  if (!shouldFade) {
    // 鼠标移入、窗口聚焦或关闭自动淡化开关时即刻恢复，不抢系统焦点
    applyMiniFadeImmediate(false);
    return;
  }
  if (immediate) {
    applyMiniFadeImmediate(true);
    return;
  }
  if (lastAppliedMiniFade === true || miniFadeTimer !== null) return;
  miniFadeTimer = window.setTimeout(() => {
    miniFadeTimer = null;
    if (
      miniMode.value &&
      s.data.miniAutoFade &&
      !miniPointerInside.value &&
      !miniWindowFocused.value
    ) {
      applyMiniFadeImmediate(true);
    }
  }, 60);
}

function toggleMiniAutoFade() {
  void settingsStore.patch({ miniAutoFade: !s.data.miniAutoFade });
}

function toggleMiniStealthCode() {
  void settingsStore.patch({ miniStealthCodeMode: !s.data.miniStealthCodeMode });
}

function scheduleHideMiniBar(delayMs = LEAVE_TOP_HIDE_MS) {
  clearMiniBarTimer();
  if (pointerInMiniTop) return;
  miniBarTimer = window.setTimeout(() => {
    miniBarTimer = null;
    if (!pointerInMiniTop) {
      miniBarRevealed.value = false;
    }
  }, delayMs);
}

async function handleToggleMiniWindow(explicit?: boolean) {
  if (miniToggleBusy) return;
  const target = explicit !== undefined ? explicit : !miniMode.value;
  if (target === miniMode.value) return;

  miniToggleBusy = true;
  captureActiveSnapshot();
  if (target) {
    dismissSelectionUi();
    clearBrowserSelection();
    readerStore.closeDrawer();
    r.lightboxSrc = null;
  }
  try {
    const applied = await setMiniWindowMode(target);
    miniMode.value = applied;
    pointerInMiniTop = false;
    clearMiniBarTimer();
    clearMiniFadeTimer();
    miniBarRevealed.value = false;
    if (applied) {
      miniWindowFocused.value = typeof document !== "undefined" ? document.hasFocus() : true;
      miniPointerInside.value = true;
      lastAppliedMiniFade = false;
      syncMiniFadeState(true);
    } else {
      lastAppliedMiniFade = null;
    }
  } catch (err) {
    toastStore.error(formatApiError(err, "切换小窗模式失败"));
  } finally {
    miniToggleBusy = false;
  }
}

function cancelPaginatedPersist() {
  if (pagePersistTimer !== null) {
    window.clearTimeout(pagePersistTimer);
    pagePersistTimer = null;
  }
}

function captureActiveSnapshot(): ScrollSnapshot {
  const snap = canvasRef.value?.captureSnapshot() ?? scrollTracker.captureSnapshot();
  lastSnapshot = snap;
  return snap;
}

function flushActiveProgress() {
  if (isPaginated.value) {
    if (pagePersistTimer !== null) {
      cancelPaginatedPersist();
      const snap = captureActiveSnapshot();
      void readerStore.persistProgress(snap.scrollRatio, snap.anchorSnippet);
    }
    return;
  }
  scrollTracker.flush();
}

/** 切后台 / pagehide / 失焦时跳过防抖，先同步采样精确阅读锚点再立即落盘，避免依赖会被后台暂停的 rAF */
function persistProgressImmediately() {
  if (!r.book || !r.chapter) return;
  cancelPaginatedPersist();
  scrollTracker.cancelPending();
  const snap = captureActiveSnapshot();
  readerStore.updateLiveScroll(snap.scrollRatio);
  const saveKey = `${r.book.summary.id}|${r.chapterIndex}|${snap.scrollRatio.toFixed(5)}|${snap.anchorSnippet}`;
  const now = performance.now();
  if (saveKey !== lastImmediateSaveKey || now - lastImmediateSaveAt > 150) {
    lastImmediateSaveKey = saveKey;
    lastImmediateSaveAt = now;
    void readerStore.persistProgress(snap.scrollRatio, snap.anchorSnippet);
  }
  void readingTracker.flush();
  flushAutoReadPatch();
}

function flushAutoReadPatch() {
  if (autoReadPatchTimer !== null) {
    window.clearTimeout(autoReadPatchTimer);
    autoReadPatchTimer = null;
  }
  if (Object.keys(pendingAutoReadPatch).length === 0) return;
  const patch = pendingAutoReadPatch;
  pendingAutoReadPatch = {};
  void settingsStore.patch(patch, true);
}

function scheduleAutoReadPatch(patch: { autoScrollSpeed?: number; autoFlipIntervalSec?: number }) {
  Object.assign(pendingAutoReadPatch, patch);
  if (autoReadPatchTimer !== null) {
    window.clearTimeout(autoReadPatchTimer);
  }
  autoReadPatchTimer = window.setTimeout(() => {
    flushAutoReadPatch();
  }, 300);
}

function adjustAutoReadStep(direction: 1 | -1) {
  if (isPaginated.value) {
    const next = Math.min(
      FLIP_INTERVAL_MAX,
      Math.max(FLIP_INTERVAL_MIN, Math.round(s.data.autoFlipIntervalSec) + direction),
    );
    if (next === s.data.autoFlipIntervalSec) return;
    settingsStore.preview({ autoFlipIntervalSec: next });
    autoRead.resetFlipTimer();
    scheduleAutoReadPatch({ autoFlipIntervalSec: next });
    return;
  }

  const next = Math.min(
    SCROLL_SPEED_MAX,
    Math.max(SCROLL_SPEED_MIN, Math.round(s.data.autoScrollSpeed) + direction * SCROLL_SPEED_STEP),
  );
  if (next === s.data.autoScrollSpeed) return;
  settingsStore.preview({ autoScrollSpeed: next });
  scheduleAutoReadPatch({ autoScrollSpeed: next });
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

function handlePointerMove(event: PointerEvent) {
  // 仅响应真实鼠标移动，避免 iOS / 触控屏点击派发模拟指针事件误触发顶栏自动收起
  if (event.pointerType && event.pointerType !== "mouse") {
    return;
  }
  if (
    event.clientX < 0 ||
    event.clientY < 0 ||
    event.clientX >= window.innerWidth ||
    event.clientY >= window.innerHeight
  ) {
    return;
  }

  if (!miniPointerInside.value) {
    miniPointerInside.value = true;
    if (miniMode.value) {
      syncMiniFadeState(true);
    }
  }

  if (miniMode.value) {
    const inMiniTop = event.clientY <= MINI_TOP_TRIGGER_HEIGHT;
    if (inMiniTop) {
      pointerInMiniTop = true;
      clearMiniBarTimer();
      miniBarRevealed.value = true;
    } else if (pointerInMiniTop) {
      pointerInMiniTop = false;
      scheduleHideMiniBar(LEAVE_TOP_HIDE_MS);
    }
    return;
  }

  if (chromePinnedOpen.value || isTouchChromeMode()) return;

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

  if (isPaginated.value) {
    scrollbarRevealed.value = false;
    return;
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

function handleDocumentMouseEnter() {
  miniPointerInside.value = true;
  if (miniMode.value) {
    syncMiniFadeState(true);
  }
}

function handleDocumentMouseLeave() {
  pointerInTopZone = false;
  pointerInMiniTop = false;
  pointerInScrollbarZone = false;
  miniPointerInside.value = false;
  clearHideTimer();
  clearMiniBarTimer();
  clearScrollbarTimer();
  miniBarRevealed.value = false;
  if (miniMode.value) {
    syncMiniFadeState(false);
  }
  if (!chromePinnedOpen.value && !isTouchChromeMode()) {
    topBarRevealed.value = false;
    scrollbarRevealed.value = false;
  }
}

function handleCenterClick() {
  if (miniMode.value) {
    if (miniBarRevealed.value) {
      clearMiniBarTimer();
      miniBarRevealed.value = false;
    } else {
      miniBarRevealed.value = true;
      scheduleHideMiniBar(IDLE_HIDE_MS);
    }
    return;
  }
  if (chromePinnedOpen.value) return;
  lastCenterToggleAt = performance.now();
  if (topBarRevealed.value) {
    clearHideTimer();
    topBarRevealed.value = false;
  } else {
    clearHideTimer();
    topBarRevealed.value = true;
    // 桌面鼠标模式保留空闲自动隐藏；触控屏/移动端保持展开，等待用户再次轻点中央或滚动收起
    if (!isTouchChromeMode()) {
      scheduleHideTopBar(IDLE_HIDE_MS);
    }
  }
}

watch(chromePinnedOpen, (pinned) => {
  if (pinned) {
    clearHideTimer();
    topBarRevealed.value = true;
  } else if (!isTouchChromeMode()) {
    scheduleHideTopBar(IDLE_HIDE_MS);
  }
});

watch(
  () => s.data.miniAutoFade,
  () => {
    syncMiniFadeState(true);
  },
);

watch(
  miniMode,
  (enabled) => {
    document.documentElement.classList.toggle("is-mini-window", enabled);
  },
  { immediate: true },
);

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
  revealElement: (el) => {
    canvasRef.value?.revealElement(el);
  },
  isElementVisible: (el, container) =>
    canvasRef.value ? canvasRef.value.isElementVisible(el, container) : true,
});

const autoRead = useAutoRead({
  isPaginated: () => isPaginated.value,
  getScrollContainer: () => scrollContainerRef.value,
  getScrollSpeed: () => s.data.autoScrollSpeed,
  getFlipIntervalSec: () => s.data.autoFlipIntervalSec,
  canRun: () =>
    Boolean(r.chapter) &&
    !r.loading &&
    !r.chapterLoading &&
    !overlayBlocked.value &&
    !hasTextSelection.value &&
    !activeHighlightId.value &&
    !toolbarSticky.value &&
    document.visibilityState === "visible",
  hasNextChapter: () => hasNext.value,
  turnNextPage: () => canvasRef.value?.turnPageBy(1, false) ?? "end",
  isAtPaginatedEnd: () => canvasRef.value?.isAtChapterEnd() ?? true,
  advanceToNextChapter: async () => {
    if (!hasNext.value) return false;
    const target = r.chapterIndex + 1;
    await handleSwitchChapter(target, { scrollRatio: 0, anchorId: null });
    await nextTick();
    return r.chapterIndex === target && Boolean(r.chapter);
  },
  onReachBookEnd: () => {
    toastStore.info("已到达本书末尾，自动阅读已暂停");
  },
});

const readingTracker = useReadingTracker({
  isActive: () => Boolean(r.book && r.chapter),
  isTtsPlaying: () => tts.isPlaying.value && !tts.isPaused.value,
  isAutoReading: () => autoRead.active.value && !autoRead.paused.value,
});

watch(
  () => [r.book?.summary.id ?? null, r.chapterIndex] as const,
  ([bookId, chapterIdx], [prevBookId, prevChapterIdx]) => {
    if (bookId && bookId === prevBookId && chapterIdx !== prevChapterIdx) {
      readingTracker.recordChapterTurn();
    }
  },
);

const scrollTracker = useScrollProgress({
  containerRef: scrollContainerRef,
  debounceMs: 500,
  onLiveChange: (snap) => {
    if (isPaginated.value) return;
    lastSnapshot = snap;
    readerStore.updateLiveScroll(snap.scrollRatio);
    if (
      isTouchChromeMode() &&
      topBarRevealed.value &&
      !chromePinnedOpen.value &&
      performance.now() - lastCenterToggleAt > 240
    ) {
      topBarRevealed.value = false;
    }
  },
  onCommit: (snap) => {
    if (isPaginated.value) return;
    lastSnapshot = snap;
    void readerStore.persistProgress(snap.scrollRatio, snap.anchorSnippet);
  },
});

function handlePageChange(payload: PageStatePayload, commit: boolean) {
  pageIndex.value = payload.pageIndex;
  totalPages.value = payload.totalPages;
  readerStore.updateLiveScroll(payload.scrollRatio);
  lastSnapshot = canvasRef.value?.captureSnapshot() ?? {
    scrollRatio: payload.scrollRatio,
    anchorSnippet: lastSnapshot.anchorSnippet,
  };
  if (commit) {
    cancelPaginatedPersist();
    pagePersistTimer = window.setTimeout(() => {
      pagePersistTimer = null;
      const snap = captureActiveSnapshot();
      void readerStore.persistProgress(snap.scrollRatio, snap.anchorSnippet);
    }, 300);
  }
}

function handleUserTurnPage() {
  if (autoRead.active.value) {
    autoRead.resetFlipTimer();
  }
  if (isTouchChromeMode() && topBarRevealed.value && !chromePinnedOpen.value) {
    clearHideTimer();
    topBarRevealed.value = false;
  }
}

async function applyRestoreRequest(
  req: NonNullable<typeof r.restoreRequest>,
  shouldSyncBottom: boolean,
) {
  const targetToken = req.token;
  await nextTick();
  canvasRef.value?.syncHighlights();
  window.requestAnimationFrame(async () => {
    if (r.restoreRequest?.token !== targetToken) return;
    if (isPaginated.value) {
      const snap = await canvasRef.value?.restorePaginatedPosition({
        highlightId: req.highlightId,
        anchorId: req.anchorId,
        anchorSnippet: req.anchorSnippet,
        scrollRatio: req.scrollRatio,
        alignEnd: shouldSyncBottom,
      });
      if (snap && r.restoreRequest?.token === targetToken) {
        lastSnapshot = snap;
        if (shouldSyncBottom || req.highlightId || req.anchorSnippet) {
          readerStore.updateLiveScroll(snap.scrollRatio);
          void readerStore.persistProgress(snap.scrollRatio, snap.anchorSnippet);
        }
      }
      return;
    }

    scrollTracker.restorePosition({
      highlightId: req.highlightId,
      anchorId: req.anchorId,
      anchorSnippet: req.anchorSnippet,
      scrollRatio: req.scrollRatio,
    });
    if (shouldSyncBottom) {
      const el = scrollContainerRef.value;
      if (el) {
        el.scrollTop = Math.max(0, el.scrollHeight - el.clientHeight);
      }
      canvasRef.value?.revealScrollUnderlay();
      const snap = scrollTracker.captureSnapshot();
      lastSnapshot = snap;
      readerStore.updateLiveScroll(snap.scrollRatio);
      void readerStore.persistProgress(snap.scrollRatio, snap.anchorSnippet);
    } else {
      canvasRef.value?.revealScrollUnderlay();
      if (req.highlightId || req.anchorSnippet) {
        const snap = scrollTracker.captureSnapshot();
        lastSnapshot = snap;
        readerStore.updateLiveScroll(snap.scrollRatio);
      }
    }
  });
}

watch(
  () => r.restoreRequest?.token,
  () => {
    const req = r.restoreRequest;
    if (!req) return;
    const shouldSyncBottom = pendingSyncBottomRestore && req.scrollRatio >= 1;
    pendingSyncBottomRestore = false;
    void applyRestoreRequest(req, shouldSyncBottom);
  },
);

watch(
  () => [readingMode.value, pageTurnMode.value] as const,
  async ([nextReading, nextTurn], [prevReading, prevTurn]) => {
    if (nextReading === prevReading && nextTurn === prevTurn) return;
    const prevWasPaginated = prevTurn !== "scroll";
    const nextIsPaginated = nextTurn !== "scroll";
    // 仅在 slide <-> curl 之间切换且分栏配置未变时，保持当前分页位置与页码不变
    if (prevWasPaginated && nextIsPaginated && nextReading === prevReading) {
      return;
    }

    dismissSelectionUi();
    clearBrowserSelection();
    cancelPaginatedPersist();
    scrollTracker.cancelPending();

    const liveSnap = captureActiveSnapshot();
    const preserved = {
      scrollRatio: liveSnap.scrollRatio || r.scrollRatio,
      anchorSnippet: liveSnap.anchorSnippet || lastSnapshot.anchorSnippet,
      blockIndex: liveSnap.blockIndex ?? lastSnapshot.blockIndex,
      charOffset: liveSnap.blockIndex !== undefined ? (liveSnap.charOffset ?? 0) : lastSnapshot.charOffset,
    };
    const el = scrollContainerRef.value;
    if (!nextIsPaginated && el) {
      el.scrollLeft = 0;
      pageIndex.value = 0;
      totalPages.value = 1;
    }

    await nextTick();
    window.requestAnimationFrame(async () => {
      if (!r.chapter) return;
      if (nextIsPaginated) {
        const snap = await canvasRef.value?.restorePaginatedPosition({
          anchorSnippet: preserved.anchorSnippet,
          blockIndex: preserved.blockIndex,
          charOffset: preserved.charOffset,
          scrollRatio: preserved.scrollRatio,
        });
        if (snap) {
          lastSnapshot = snap;
          readerStore.updateLiveScroll(snap.scrollRatio);
        }
      } else {
        scrollTracker.restorePosition({
          anchorSnippet: preserved.anchorSnippet,
          blockIndex: preserved.blockIndex,
          charOffset: preserved.charOffset,
          scrollRatio: preserved.scrollRatio,
        });
        const snap = scrollTracker.captureSnapshot();
        lastSnapshot = snap;
        readerStore.updateLiveScroll(snap.scrollRatio);
      }
    });

    if (autoRead.active.value) {
      autoRead.resetFlipTimer();
    }
  },
);

// 抽屉、弹窗、划词选区或批注气泡出现时自动暂停自动阅读
watch(
  [overlayBlocked, hasTextSelection, () => Boolean(activeHighlightId.value), toolbarSticky],
  ([blocked, selecting, editingHl, sticky]) => {
    if ((blocked || selecting || editingHl || sticky) && autoRead.active.value && !autoRead.paused.value) {
      autoRead.pause();
    }
  },
);

// 打开抽屉/弹窗时顺手收起划词浮层，避免叠层干扰
watch(overlayBlocked, (blocked) => {
  if (blocked) {
    dismissSelectionUi();
  }
});

// 章节内容切换或重新渲染后衔接自动连播
watch(
  () => r.chapter,
  async (chapter) => {
    dismissSelectionUi();
    cancelTtsResumeRaf();
    if (!chapter) {
      autoRead.stop();
      return;
    }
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
    void applyRestoreRequest(r.restoreRequest, false);
  } else if (isPaginated.value && r.chapter) {
    void nextTick().then(() =>
      canvasRef.value?.restorePaginatedPosition({ scrollRatio: r.scrollRatio }),
    );
  }
}

function handleCanvasUnmounted(el: HTMLElement | null) {
  flushActiveProgress();
  scrollTracker.detach(el);
  scrollContainerRef.value = null;
}

async function handleSwitchChapter(
  index: number,
  options?: {
    scrollRatio?: number;
    anchorSnippet?: string;
    anchorId?: string | null;
    highlightId?: string | null;
    syncBottomAfterRestore?: boolean;
  },
) {
  dismissSelectionUi();
  clearBrowserSelection();
  const wasPlaying = tts.isPlaying.value;
  if (wasPlaying && !autoSpeakNextChapter) {
    autoSpeakNextChapter = true;
    tts.stop(false);
  }
  pendingSyncBottomRestore = Boolean(options?.syncBottomAfterRestore);
  cancelPaginatedPersist();
  scrollTracker.cancelPending();
  await readerStore.goToChapter(index, options);
  if (r.chapterIndex !== index) {
    pendingSyncBottomRestore = false;
  }
}

function handlePrevChapter() {
  if (!hasPrev.value) return;
  void handleSwitchChapter(r.chapterIndex - 1, { scrollRatio: 0, anchorId: null });
}

function handleWheelPrevChapter() {
  if (!hasPrev.value) return;
  void handleSwitchChapter(r.chapterIndex - 1, {
    scrollRatio: 1,
    anchorSnippet: "",
    anchorId: null,
    syncBottomAfterRestore: true,
  });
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

function handleJumpHighlight(item: BookHighlight) {
  readerStore.closeDrawer();
  void handleSwitchChapter(item.chapterIndex, {
    scrollRatio: 0,
    anchorSnippet: item.quoteText.slice(0, 40),
    anchorId: null,
    highlightId: item.id,
  });
}

function handleAddBookmark() {
  const snap = captureActiveSnapshot();
  void readerStore.addBookmarkAt(snap.scrollRatio, snap.anchorSnippet);
}

function handleTextSelected(anchor: SelectionAnchor) {
  activeHighlightId.value = null;
  highlightRect.value = null;
  selectionAnchor.value = anchor;
}

function handleHighlightClick(payload: { id: string; rect: DOMRect }) {
  selectionAnchor.value = null;
  activeHighlightId.value = payload.id;
  highlightRect.value = payload.rect;
}

async function handleCreateHighlight(color: HighlightColor) {
  const anchor = selectionAnchor.value;
  if (!anchor) return;
  const fallbackRect = anchor.rect;
  const created = await readerStore.addHighlight({
    quoteText: anchor.quoteText,
    prefixContext: anchor.prefixContext,
    suffixContext: anchor.suffixContext,
    color,
  });
  clearBrowserSelection();
  selectionAnchor.value = null;
  if (!created) return;

  await nextTick();
  canvasRef.value?.syncHighlights();
  const marks = scrollContainerRef.value?.querySelectorAll<HTMLElement>(
    "mark.reader-highlight[data-highlight-id]",
  );
  let targetRect = fallbackRect;
  if (marks) {
    for (let i = 0; i < marks.length; i += 1) {
      if (marks[i].dataset.highlightId === created.id) {
        targetRect = marks[i].getBoundingClientRect();
        break;
      }
    }
  }
  activeHighlightId.value = created.id;
  highlightRect.value = targetRect;
}

function handleUpdateHighlight(highlightId: string, patch: { color?: HighlightColor; note?: string }) {
  void readerStore.editHighlight(highlightId, patch);
}

async function handleDeleteHighlight(highlightId: string) {
  if (activeHighlightId.value === highlightId) {
    dismissSelectionUi();
  }
  await readerStore.removeHighlight(highlightId);
}

async function handleQuickPurify(scope: PurifyScope) {
  const anchor = selectionAnchor.value;
  const bookId = r.book?.summary.id;
  if (!anchor || !bookId || purifyingSelection.value) return;

  const targetText = anchor.displayText.trim();
  if (!targetText) return;
  const shortLabel = targetText.replace(/\s+/g, " ").slice(0, 18);
  const pattern = escapeRegexLiteral(targetText);

  purifyingSelection.value = true;
  try {
    const snap = captureActiveSnapshot();
    cancelPaginatedPersist();
    scrollTracker.cancelPending();
    await readerStore.persistProgress(snap.scrollRatio, snap.anchorSnippet);

    await savePurifyRule({
      name: `划词净化：${shortLabel}`,
      pattern,
      replacement: "",
      isRegex: true,
      isEnabled: true,
      scope,
      bookId: scope === "book" ? bookId : null,
      priority: 100,
    });
    await applyPurifyRulesToBook(bookId);
    dismissSelectionUi();
    clearBrowserSelection();
    await handlePurifyApplied();
    toastStore.success(scope === "book" ? "已净化本书匹配文本" : "已添加全局净化规则并刷新");
  } catch (err) {
    toastStore.error(formatApiError(err, "添加净化规则失败"));
  } finally {
    purifyingSelection.value = false;
  }
}

function handleSearchSelection(keyword: string) {
  const trimmed = keyword.trim();
  dismissSelectionUi();
  clearBrowserSelection();
  if (!trimmed) return;
  searchKeyword.value = trimmed;
  searchTriggerToken.value += 1;
  r.activeDrawer = "search";
}

function handleAskAiSelection(quote: string) {
  const trimmed = quote.trim();
  dismissSelectionUi();
  clearBrowserSelection();
  if (!trimmed) return;
  aiPendingQuote.value = trimmed;
  aiPendingQuoteToken.value += 1;
  r.activeDrawer = "ai";
}

function copyTextFallback(text: string): boolean {
  try {
    const textarea = document.createElement("textarea");
    textarea.value = text;
    textarea.setAttribute("readonly", "readonly");
    textarea.style.cssText = "position:fixed;left:-9999px;top:0;opacity:0;";
    document.body.appendChild(textarea);
    textarea.focus();
    textarea.select();
    const ok = document.execCommand("copy");
    document.body.removeChild(textarea);
    return ok;
  } catch {
    return false;
  }
}

async function handleCopySelection(text: string) {
  dismissSelectionUi();
  clearBrowserSelection();
  if (!text) return;
  try {
    await window.navigator.clipboard.writeText(text);
    toastStore.success("已复制到剪贴板");
  } catch {
    if (copyTextFallback(text)) {
      toastStore.success("已复制到剪贴板");
    } else {
      toastStore.error("复制失败");
    }
  }
}

async function handlePurifyApplied() {
  autoSpeakNextChapter = false;
  if (tts.visible.value) {
    tts.stop(false);
  }
  cancelPaginatedPersist();
  scrollTracker.cancelPending();
  await readerStore.reloadCurrentBook();
}

function handleToggleDrawer(drawer: Parameters<typeof readerStore.toggleDrawer>[0]) {
  if (drawer === "purify" && r.activeDrawer !== "purify") {
    const snap = captureActiveSnapshot();
    cancelPaginatedPersist();
    scrollTracker.cancelPending();
    void readerStore.persistProgress(snap.scrollRatio, snap.anchorSnippet);
  }
  readerStore.toggleDrawer(drawer);
}

function handleToggleAutoRead() {
  if (!autoRead.active.value) {
    dismissSelectionUi();
    clearBrowserSelection();
    if (overlayBlocked.value || !r.chapter) return;
  }
  autoRead.toggle();
}

async function handleTogglePin() {
  const next = !s.data.alwaysOnTop;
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
  if (settingsDialogOpen.value) {
    settingsDialogOpen.value = false;
    return;
  }
  if (selectionAnchor.value || activeHighlightId.value) {
    dismissSelectionUi();
    clearBrowserSelection();
    return;
  }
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
  autoRead.stop();
  flushAutoReadPatch();
  dismissSelectionUi();
  clearBrowserSelection();
  autoSpeakNextChapter = false;
  cancelTtsResumeRaf();
  tts.stop(true);
  const snap = captureActiveSnapshot();
  cancelPaginatedPersist();
  scrollTracker.cancelPending();
  await readerStore.persistProgress(snap.scrollRatio, snap.anchorSnippet);
  await readingTracker.flush();
  if (miniMode.value) {
    clearMiniFadeTimer();
    lastAppliedMiniFade = null;
    try {
      await setMiniWindowMode(false);
    } catch {
      // 忽略还原窗口异常，避免阻断返回书架
    }
    miniMode.value = false;
  }
  emit("back");
}

function handleWindowFocus() {
  miniWindowFocused.value = true;
  if (miniMode.value) {
    syncMiniFadeState(true);
  }
}

function handleWindowBlur() {
  miniWindowFocused.value = false;
  if (miniMode.value) {
    syncMiniFadeState(false);
  }
  persistProgressImmediately();
}

function handleVisibilityChange() {
  if (document.visibilityState === "hidden") {
    if (autoRead.active.value && !autoRead.paused.value) {
      autoRead.pause();
    }
    persistProgressImmediately();
  }
}

function handlePageHide() {
  persistProgressImmediately();
}

useReaderShortcuts({
  onArrowLeft: () => {
    if (r.lightboxSrc || updaterStore.state.dialogOpen) return;
    if (isPaginated.value) {
      canvasRef.value?.turnPageBy(-1, true);
    } else {
      handlePrevChapter();
    }
  },
  onArrowRight: () => {
    if (r.lightboxSrc || updaterStore.state.dialogOpen) return;
    if (isPaginated.value) {
      canvasRef.value?.turnPageBy(1, true);
    } else {
      handleNextChapter();
    }
  },
  onPageDown: () => {
    if (r.lightboxSrc || updaterStore.state.dialogOpen) return;
    canvasRef.value?.pageBy(1, true);
  },
  onPageUp: () => {
    if (r.lightboxSrc || updaterStore.state.dialogOpen) return;
    canvasRef.value?.pageBy(-1, true);
  },
  onSpace: (shiftKey) => {
    if (r.lightboxSrc || updaterStore.state.dialogOpen) return;
    if (autoRead.active.value && !shiftKey) {
      autoRead.toggle();
      return;
    }
    canvasRef.value?.pageBy(shiftKey ? -1 : 1, true);
  },
  onToggleAutoRead: handleToggleAutoRead,
  onToggleMiniWindow: () => {
    void handleToggleMiniWindow();
  },
  onArrowUp: () => {
    if (!autoRead.active.value || overlayBlocked.value) return false;
    adjustAutoReadStep(1);
    return true;
  },
  onArrowDown: () => {
    if (!autoRead.active.value || overlayBlocked.value) return false;
    adjustAutoReadStep(-1);
    return true;
  },
  onToggleToc: () => readerStore.toggleDrawer("toc"),
  onOpenSearch: () => {
    r.activeDrawer = "search";
  },
  onToggleAppearance: () => readerStore.toggleDrawer("appearance"),
  onToggleAi: () => {
    if (miniMode.value) return;
    readerStore.toggleDrawer("ai");
  },
  onAddBookmark: handleAddBookmark,
  onToggleFullscreen: () => {
    void handleToggleFullscreen();
  },
  onEscape: () => {
    void handleEscape();
  },
});

onMounted(() => {
  document.documentElement.classList.add("is-reader-active");
  syncThemeMetaColor(settingsStore.effectiveTheme.value, true);
  window.addEventListener("pointermove", handlePointerMove, { passive: true });
  document.documentElement.addEventListener("mouseenter", handleDocumentMouseEnter);
  document.documentElement.addEventListener("mouseleave", handleDocumentMouseLeave);
  document.addEventListener("visibilitychange", handleVisibilityChange);
  window.addEventListener("pagehide", handlePageHide);
  window.addEventListener("focus", handleWindowFocus);
  window.addEventListener("blur", handleWindowBlur);
  window.addEventListener("beforeunload", handleWindowBlur);
  if (!isTouchChromeMode()) {
    scheduleHideTopBar(IDLE_HIDE_MS);
  }
});

onBeforeUnmount(() => {
  document.documentElement.classList.remove("is-reader-active");
  document.documentElement.classList.remove("is-mini-window");
  syncThemeMetaColor(settingsStore.effectiveTheme.value, false);
  autoRead.stop();
  flushAutoReadPatch();
  clearHideTimer();
  clearMiniBarTimer();
  clearMiniFadeTimer();
  clearScrollbarTimer();
  cancelTtsResumeRaf();
  window.removeEventListener("pointermove", handlePointerMove);
  document.documentElement.removeEventListener("mouseenter", handleDocumentMouseEnter);
  document.documentElement.removeEventListener("mouseleave", handleDocumentMouseLeave);
  document.removeEventListener("visibilitychange", handleVisibilityChange);
  window.removeEventListener("pagehide", handlePageHide);
  window.removeEventListener("focus", handleWindowFocus);
  window.removeEventListener("blur", handleWindowBlur);
  window.removeEventListener("beforeunload", handleWindowBlur);
  flushActiveProgress();
});
</script>

<template>
  <div class="reader-page">
    <div class="reader-top-drag-region" data-tauri-drag-region aria-hidden="true" />

    <div
      v-if="miniMode"
      class="mini-topbar"
      :class="{ 'is-hidden': !miniBarRevealed }"
      data-tauri-drag-region
    >
      <span class="mini-topbar-title text-ellipsis" data-tauri-drag-region>
        {{ currentChapterTitle || r.book?.summary.title || "QuietRead" }}
      </span>
      <div class="mini-topbar-actions">
        <button
          type="button"
          class="mini-icon-btn"
          :class="{ 'is-active': s.data.miniAutoFade }"
          :title="s.data.miniAutoFade ? '关闭失焦自动淡化' : '开启失焦自动淡化'"
          :aria-label="s.data.miniAutoFade ? '关闭失焦自动淡化' : '开启失焦自动淡化'"
          @click="toggleMiniAutoFade"
        >
          <EyeOff v-if="s.data.miniAutoFade" :size="11.5" :stroke-width="1.6" />
          <Eye v-else :size="11.5" :stroke-width="1.6" />
        </button>
        <button
          type="button"
          class="mini-icon-btn"
          :class="{ 'is-active': s.data.miniStealthCodeMode }"
          :title="s.data.miniStealthCodeMode ? '关闭等宽代码伪装' : '开启等宽代码伪装'"
          :aria-label="s.data.miniStealthCodeMode ? '关闭等宽代码伪装' : '开启等宽代码伪装'"
          @click="toggleMiniStealthCode"
        >
          <Code2 :size="11.5" :stroke-width="1.6" />
        </button>
        <button
          type="button"
          class="mini-restore-btn"
          title="还原窗口 (Alt+M)"
          aria-label="还原窗口"
          @click="void handleToggleMiniWindow(false)"
        >
          <Maximize2 :size="11.5" :stroke-width="1.6" />
          <span>还原</span>
        </button>
      </div>
    </div>

    <div v-else class="reader-topbar-wrap" :class="{ 'is-hidden': !isTopBarVisible }">
      <ReaderTopBar
        :book-title="r.book?.summary.title ?? 'QuietRead'"
        :chapter-title="currentChapterTitle"
        :active-drawer="r.activeDrawer"
        :always-on-top="s.data.alwaysOnTop"
        :tts-active="tts.visible.value"
        :auto-read-active="autoRead.active.value"
        :auto-read-paused="autoRead.paused.value"
        @back="handleBack"
        @toggle-drawer="handleToggleDrawer"
        @toggle-pin="handleTogglePin"
        @toggle-tts="tts.togglePanel()"
        @toggle-auto-read="handleToggleAutoRead"
        @toggle-mini="void handleToggleMiniWindow(true)"
      />
    </div>

    <ReaderCanvas
      ref="canvasRef"
      :chapter="r.chapter"
      :chapter-render-seq="r.chapterRenderSeq"
      :highlights="currentChapterHighlights"
      :loading="r.loading || r.chapterLoading"
      :error="r.error"
      :has-prev="hasPrev"
      :has-next="hasNext"
      :reading-mode="readingMode"
      :page-turn-mode="pageTurnMode"
      :content-width="s.data.contentWidth"
      :page-padding-x="s.data.pagePaddingX"
      :layout-key="layoutKey"
      :scrollbar-hidden="isScrollbarHidden"
      :top-bar-visible="isTopBarVisible"
      :mini-mode="miniMode"
      :stealth-code-mode="s.data.miniStealthCodeMode"
      :wheel-switch-disabled="wheelSwitchDisabled"
      @mounted="handleCanvasMounted"
      @unmounted="handleCanvasUnmounted"
      @prev-chapter="handlePrevChapter"
      @next-chapter="handleNextChapter"
      @wheel-prev-chapter="handleWheelPrevChapter"
      @wheel-next-chapter="handleNextChapter"
      @page-change="handlePageChange"
      @user-turn-page="handleUserTurnPage"
      @text-selected="handleTextSelected"
      @highlight-click="handleHighlightClick"
      @dismiss-selection-ui="dismissSelectionUi"
      @selection-cleared="handleSelectionCleared"
      @selection-presence-change="(present) => (hasTextSelection = present)"
      @center-click="handleCenterClick"
      @epub-link="
        (href) => {
          flushActiveProgress();
          void readerStore.followEpubHref(href);
        }
      "
      @preview-image="(src) => (r.lightboxSrc = src)"
      @retry="
        () => {
          if (r.book) void readerStore.goToChapter(r.chapterIndex, { scrollRatio: r.scrollRatio });
        }
      "
    >
      <template #overlay>
        <AutoReadBar
          :visible="autoRead.active.value"
          :paused="autoRead.paused.value"
          :is-paginated="isPaginated"
          :scroll-speed="s.data.autoScrollSpeed"
          :flip-interval-sec="s.data.autoFlipIntervalSec"
          :flip-remaining-sec="autoRead.flipRemainingSec.value"
          :waiting-next-chapter="autoRead.waitingNextChapter.value"
          @toggle-pause="autoRead.toggle()"
          @stop="autoRead.stop()"
          @decrease="adjustAutoReadStep(-1)"
          @increase="adjustAutoReadStep(1)"
        />
      </template>
    </ReaderCanvas>

    <EdgeProgressRail
      :bookmarks="r.bookmarks"
      :highlights="r.highlights"
      :chapters="r.chapters"
      :total-chapters="totalChapters"
      :visible="!miniMode && Boolean(r.chapter)"
      @jump-bookmark="handleJumpBookmark"
      @jump-highlight="handleJumpHighlight"
    />

    <SelectionToolbar
      :selection="selectionAnchor"
      :active-highlight="activeHighlight"
      :highlight-rect="highlightRect"
      :purifying="purifyingSelection"
      @highlight="(color) => void handleCreateHighlight(color)"
      @purify="(scope) => void handleQuickPurify(scope)"
      @search="handleSearchSelection"
      @ask-ai="handleAskAiSelection"
      @copy="(text) => void handleCopySelection(text)"
      @update-highlight="handleUpdateHighlight"
      @delete-highlight="(id) => void handleDeleteHighlight(id)"
      @close="
        () => {
          dismissSelectionUi();
          clearBrowserSelection();
        }
      "
      @panel-mode-change="(sticky) => (toolbarSticky = sticky)"
    />

    <TtsControlBar
      :visible="tts.visible.value"
      :is-playing="tts.isPlaying.value"
      :engine="tts.engine.value"
      :edge-voice="tts.edgeVoice.value"
      :edge-voices="tts.edgeVoices.value"
      :custom-voice-label="tts.customVoiceLabel.value"
      :fallback-to-local="tts.fallbackToLocal.value"
      :rate="tts.rate.value"
      :voice-u-r-i="tts.selectedVoiceURI.value"
      :voices="tts.voices.value"
      :current-index="tts.currentIndex.value"
      :total-segments="tts.totalSegments.value"
      :sleep-mode="tts.sleepMode.value"
      :sleep-remaining-sec="tts.sleepRemainingSec.value"
      @toggle-play="tts.togglePlayPause()"
      @prev="tts.prevSegment()"
      @next="tts.nextSegment()"
      @change-engine="tts.setEngine"
      @change-edge-voice="tts.setEdgeVoice"
      @change-rate="tts.setRate"
      @change-voice="tts.setVoice"
      @change-sleep="tts.setSleepTimer"
      @open-settings="openSettingsAt('tts')"
      @stop="
        () => {
          autoSpeakNextChapter = false;
          tts.stop(true);
        }
      "
    />

    <div
      v-if="!miniMode"
      class="reader-status-wrap"
      :class="{ 'is-hidden': !isTopBarVisible }"
    >
      <ReaderStatusBar
        :chapter-index="r.chapterIndex"
        :total-chapters="totalChapters"
        :read-percent="r.readPercent"
        :has-prev="hasPrev"
        :has-next="hasNext"
        :paginated="isPaginated"
        :page-index="pageIndex"
        :total-pages="totalPages"
        :auto-flip-active="autoRead.active.value"
        :auto-flip-paused="autoRead.paused.value"
        :auto-flip-waiting="autoRead.waitingNextChapter.value"
        :auto-flip-remaining-sec="autoRead.flipRemainingSec.value"
        :auto-flip-progress="autoRead.flipProgress.value"
        @prev-chapter="handlePrevChapter"
        @next-chapter="handleNextChapter"
        @toggle-mini="void handleToggleMiniWindow(true)"
      />
    </div>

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
      :highlights="r.highlights"
      :chapters="r.chapters"
      @close="readerStore.closeDrawer()"
      @add="handleAddBookmark"
      @jump="handleJumpBookmark"
      @update-note="(id, note) => void readerStore.editBookmarkNote(id, note)"
      @remove="readerStore.removeBookmark"
      @jump-highlight="handleJumpHighlight"
      @update-highlight-note="(id, note) => handleUpdateHighlight(id, { note })"
      @remove-highlight="(id) => void handleDeleteHighlight(id)"
    />

    <SearchDrawer
      :open="r.activeDrawer === 'search'"
      :book-id="r.book?.summary.id ?? null"
      :initial-keyword="searchKeyword"
      :search-trigger-token="searchTriggerToken"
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

    <AiAssistantDrawer
      :open="r.activeDrawer === 'ai'"
      :book-id="r.book?.summary.id ?? null"
      :chapter-index="r.chapterIndex"
      :chapters="r.chapters"
      :chapter-text="currentChapterPlainText"
      :pending-quote="aiPendingQuote"
      :pending-quote-token="aiPendingQuoteToken"
      @close="readerStore.closeDrawer()"
      @open-settings="openSettingsAt('ai')"
    />

    <SystemSettingsDialog
      :open="settingsDialogOpen"
      :initial-tab="settingsInitialTab"
      @close="settingsDialogOpen = false"
      @restored="
        () => {
          settingsDialogOpen = false;
          void handleBack();
        }
      "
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
  background-color: var(--bg-reader);
}

/* 沉浸隐藏态及顶栏滑出过渡期内保留顶部边缘拖拽热区，层级低于顶栏且不阻断悬停唤出 */
.reader-top-drag-region {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  height: 14px;
  z-index: var(--z-sticky);
  background: transparent;
  user-select: none;
}

/* 仅使用 opacity 与 transform 合成器属性过渡；毛玻璃背景保持 0.84 不透明度保底可读性 */
.reader-topbar-wrap {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  z-index: var(--z-reader-chrome);
  padding-top: var(--safe-top);
  background-color: var(--glass-bg-reader);
  backdrop-filter: var(--glass-filter);
  -webkit-backdrop-filter: var(--glass-filter);
  border-bottom: 1px solid var(--glass-border);
  box-shadow: 0 4px 18px rgba(0, 0, 0, 0.04);
  opacity: 1;
  transform: translateY(0);
  transition: opacity 180ms cubic-bezier(0.22, 1, 0.36, 1),
    transform 180ms cubic-bezier(0.22, 1, 0.36, 1);
  will-change: opacity, transform;
}

.reader-topbar-wrap.is-hidden {
  opacity: 0;
  transform: translateY(-100%);
  pointer-events: none;
}

.reader-status-wrap {
  flex-shrink: 0;
}

@media (max-width: 639px) {
  .reader-top-drag-region {
    display: none;
  }

  .reader-status-wrap {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    z-index: var(--z-reader-chrome);
    opacity: 1;
    transform: translateY(0);
    transition: opacity 180ms cubic-bezier(0.22, 1, 0.36, 1),
      transform 180ms cubic-bezier(0.22, 1, 0.36, 1);
    will-change: opacity, transform;
  }

  .reader-status-wrap.is-hidden {
    opacity: 0;
    transform: translateY(100%);
    pointer-events: none;
  }
}

.mini-topbar {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  height: 28px;
  z-index: var(--z-reader-chrome);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 0 6px 0 10px;
  border-bottom: 1px solid var(--border-subtle);
  background-color: var(--bg-elevated);
  color: var(--text-secondary);
  font-size: 11.5px;
  user-select: none;
  opacity: 1;
  transform: translateY(0);
  transition: opacity 150ms ease, transform 150ms ease;
}

.mini-topbar.is-hidden {
  opacity: 0;
  transform: translateY(-100%);
  pointer-events: none;
}

.mini-topbar-title {
  flex: 1;
  min-width: 0;
}

.mini-topbar-actions {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
}

.mini-icon-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 21px;
  height: 21px;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-xs);
  background-color: var(--bg-page);
  color: var(--text-secondary);
  transition: background-color var(--transition-fast), border-color var(--transition-fast),
    color var(--transition-fast);
}

.mini-icon-btn:hover {
  background-color: var(--bg-hover);
  border-color: var(--border-strong);
  color: var(--text-primary);
}

.mini-icon-btn.is-active {
  background-color: var(--accent-soft);
  border-color: var(--accent);
  color: var(--accent);
}

.mini-restore-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 21px;
  padding: 0 8px;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-xs);
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-size: 11px;
  flex-shrink: 0;
}

.mini-restore-btn:hover {
  background-color: var(--bg-hover);
  border-color: var(--border-strong);
}
</style>
