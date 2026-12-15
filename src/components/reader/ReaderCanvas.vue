<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { ArrowDown, ArrowUp, ChevronLeft, ChevronRight } from "lucide-vue-next";
import type { BookHighlight, ChapterContent, ReadingMode } from "@/types";
import type { ScrollSnapshot } from "@/composables/useScrollProgress";
import {
  applyHighlightsToDom,
  extractSelectionAnchor,
  type SelectionAnchor,
} from "@/utils/highlights";

type EdgeDirection = "prev" | "next";

export interface PageStatePayload {
  pageIndex: number;
  totalPages: number;
  effectiveColumns: 1 | 2;
  scrollRatio: number;
}

const EDGE_EPSILON = 2;
const INERTIA_LOCK_MS = 260;
const DISCRETE_DELTA_THRESHOLD = 50;
const TOUCHPAD_HINT_DELTA = 40;
const TOUCHPAD_TRIGGER_DELTA = 220;
const CHARGE_RESET_MS = 1000;
const SWITCH_COOLDOWN_MS = 500;
const PAGINATED_WHEEL_THROTTLE_MS = 120;
const LINE_DELTA_PX = 32;
const DUAL_MIN_VIEWPORT_WIDTH = 860;
const PAGE_TOP_INSET = 52;
const PAGE_BOTTOM_INSET = 24;
const MINI_PAGE_INSET = 12;
const IMAGE_RELAYOUT_DEBOUNCE_MS = 120;
const SINGLE_COL_GAP = 40;
const DUAL_COL_GAP = 48;
const TAP_ZONE_RATIO = 0.15;
const BLOCK_SELECTOR = "p, h1, h2, h3, h4, h5, h6, blockquote, li";

const props = defineProps<{
  chapter: ChapterContent | null;
  chapterRenderSeq: number;
  highlights: BookHighlight[];
  loading: boolean;
  error: string | null;
  hasPrev: boolean;
  hasNext: boolean;
  readingMode: ReadingMode;
  contentWidth: number;
  pagePaddingX: number;
  layoutKey: string;
  scrollbarHidden?: boolean;
  topBarVisible?: boolean;
  miniMode?: boolean;
  stealthCodeMode?: boolean;
  wheelSwitchDisabled?: boolean;
}>();

const emit = defineEmits<{
  mounted: [el: HTMLElement];
  unmounted: [el: HTMLElement | null];
  prevChapter: [];
  nextChapter: [];
  wheelPrevChapter: [];
  wheelNextChapter: [];
  pageChange: [payload: PageStatePayload, commit: boolean];
  userTurnPage: [];
  textSelected: [anchor: SelectionAnchor];
  highlightClick: [payload: { id: string; rect: DOMRect }];
  dismissSelectionUi: [];
  selectionCleared: [];
  selectionPresenceChange: [hasSelection: boolean];
  epubLink: [href: string];
  previewImage: [src: string];
  centerClick: [];
  retry: [];
}>();

const wrapEl = ref<HTMLElement | null>(null);
const scrollEl = ref<HTMLElement | null>(null);
const articleEl = ref<HTMLElement | null>(null);
const dualSpacerEl = ref<HTMLElement | null>(null);
const edgeHint = ref<EdgeDirection | null>(null);

const isPaginated = computed(() => props.readingMode !== "scroll");
const isStealthCode = computed(() => Boolean(props.miniMode && props.stealthCodeMode));

const stageWidth = ref(760);
const stageHeight = ref(600);
const columnWidth = ref(760);
const columnGap = ref(SINGLE_COL_GAP);
const effectiveColumns = ref<1 | 2>(1);
const currentPage = ref(0);
const totalPages = ref(1);

let lastScrollTop = 0;
let lastScrollMoveAt = 0;
let chargeDir: EdgeDirection | null = null;
let discreteTicks = 0;
let smoothDelta = 0;
let chargeResetTimer: number | null = null;
let cooldownUntil = 0;
let paginatedWheelUntil = 0;
let applyingPageScroll = false;
let suppressNextClick = false;
let selectionTimer: number | null = null;
let imageRelayoutTimer: number | null = null;
let resizeRafId: number | null = null;
let resizeObserver: ResizeObserver | null = null;
let lastKnownRatio = 0;
let lastKnownSnippet = "";

const paginatedScrollStyle = computed(() => {
  if (!isPaginated.value) return undefined;
  const topInset = props.miniMode ? MINI_PAGE_INSET : PAGE_TOP_INSET;
  const bottomInset = props.miniMode ? MINI_PAGE_INSET : PAGE_BOTTOM_INSET;
  return {
    width: `${stageWidth.value}px`,
    height: `${stageHeight.value}px`,
    marginTop: `${topInset}px`,
    marginBottom: `${bottomInset}px`,
  };
});

const paginatedArticleStyle = computed(() => {
  if (!isPaginated.value) return undefined;
  return {
    width: `${stageWidth.value}px`,
    height: `${stageHeight.value}px`,
    columnWidth: `${columnWidth.value}px`,
    columnCount: String(effectiveColumns.value),
    columnGap: `${columnGap.value}px`,
    "--page-stage-height": `${stageHeight.value}px`,
  } as Record<string, string>;
});

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

function getColumnStride(): number {
  return Math.max(1, columnWidth.value + columnGap.value);
}

function getPageStride(): number {
  return getColumnStride() * effectiveColumns.value;
}

function ratioForPage(pageIdx: number, total: number): number {
  if (total <= 1) return 0;
  return clamp(pageIdx / (total - 1), 0, 1);
}

function normalizeSnippet(raw: string): string {
  return raw.replace(/\s+/g, " ").trim().slice(0, 40);
}

function clearChargeResetTimer() {
  if (chargeResetTimer !== null) {
    window.clearTimeout(chargeResetTimer);
    chargeResetTimer = null;
  }
}

function resetEdgeCharge() {
  clearChargeResetTimer();
  chargeDir = null;
  discreteTicks = 0;
  smoothDelta = 0;
  edgeHint.value = null;
}

function scheduleChargeReset() {
  clearChargeResetTimer();
  chargeResetTimer = window.setTimeout(() => {
    chargeResetTimer = null;
    resetEdgeCharge();
  }, CHARGE_RESET_MS);
}

function emitPageState(commit: boolean) {
  const ratio = ratioForPage(currentPage.value, totalPages.value);
  lastKnownRatio = ratio;
  emit(
    "pageChange",
    {
      pageIndex: currentPage.value,
      totalPages: totalPages.value,
      effectiveColumns: effectiveColumns.value,
      scrollRatio: ratio,
    },
    commit,
  );
}

function computePageGeometry() {
  const wrap = wrapEl.value;
  if (!wrap || !isPaginated.value) return;
  const cs = window.getComputedStyle(wrap);
  const padX = (parseFloat(cs.paddingLeft) || 0) + (parseFloat(cs.paddingRight) || 0);
  const padY = (parseFloat(cs.paddingTop) || 0) + (parseFloat(cs.paddingBottom) || 0);
  const wrapWidth = Math.floor(wrap.clientWidth - padX);
  const wrapHeight = Math.floor(wrap.clientHeight - padY);
  if (wrapWidth <= 0 || wrapHeight <= 0) return;

  const isMini = Boolean(props.miniMode);
  const cols: 1 | 2 =
    !isMini && props.readingMode === "paginated-dual" && wrapWidth >= DUAL_MIN_VIEWPORT_WIDTH ? 2 : 1;
  const gap = cols === 2 ? DUAL_COL_GAP : SINGLE_COL_GAP;
  const topInset = isMini ? MINI_PAGE_INSET : PAGE_TOP_INSET;
  const bottomInset = isMini ? MINI_PAGE_INSET : PAGE_BOTTOM_INSET;
  const minSidePad = wrapWidth < 640 ? 16 : 24;
  const sidePad = isMini
    ? MINI_PAGE_INSET
    : Math.max(minSidePad, Math.min(Math.floor(props.pagePaddingX), Math.floor(wrapWidth * 0.1)));
  const availWidth = Math.max(isMini ? 180 : 260, wrapWidth - sidePad * 2);
  const nextHeight = Math.max(isMini ? 100 : 180, wrapHeight - topInset - bottomInset);

  let nextColWidth: number;
  let nextStageWidth: number;
  if (cols === 1) {
    nextColWidth = Math.max(isMini ? 180 : 240, Math.min(Math.floor(props.contentWidth), availWidth));
    nextStageWidth = nextColWidth;
  } else {
    const desiredDual = Math.floor(props.contentWidth) * 2 + gap;
    const boundedDual = Math.min(desiredDual, availWidth);
    nextColWidth = Math.max(180, Math.floor((boundedDual - gap) / 2));
    nextStageWidth = nextColWidth * 2 + gap;
  }

  effectiveColumns.value = cols;
  columnGap.value = gap;
  columnWidth.value = nextColWidth;
  stageWidth.value = nextStageWidth;
  stageHeight.value = nextHeight;
}

function applyIntegerPageScroll(targetIdx: number) {
  const el = scrollEl.value;
  const clamped = clamp(targetIdx, 0, Math.max(0, totalPages.value - 1));
  currentPage.value = clamped;
  if (!el || !isPaginated.value) return;
  applyingPageScroll = true;
  el.scrollLeft = clamped * getPageStride();
  el.scrollTop = 0;
  applyingPageScroll = false;
}

/** 测量多栏真实列数；双栏末页若为奇数栏则启用章末占位栏，确保末栏固定左半屏、右半屏留白 */
function measurePaginationColumns() {
  const el = scrollEl.value;
  const spacer = dualSpacerEl.value;
  if (!el || !isPaginated.value || !props.chapter) {
    if (spacer) {
      spacer.style.display = "none";
    }
    totalPages.value = 1;
    currentPage.value = 0;
    return;
  }

  if (spacer) {
    spacer.style.display = "none";
    spacer.style.breakBefore = "column";
    spacer.style.height = "1px";
  }

  const cols = effectiveColumns.value;
  const gap = columnGap.value;
  const colStride = getColumnStride();
  const rawScrollWidth = el.scrollWidth;
  const totalColumns = Math.max(1, Math.ceil((rawScrollWidth + gap - 4) / colStride));

  if (cols === 2 && spacer && totalColumns > 2 && totalColumns % 2 === 1) {
    const expectedWidth = (totalColumns + 1) * colStride - gap;
    spacer.style.display = "block";
    if (el.scrollWidth > expectedWidth + 8) {
      // 避免紧接自然分栏处时 break-before: column 多推出额外一栏
      spacer.style.breakBefore = "auto";
    }
    if (el.scrollWidth < expectedWidth - 8) {
      spacer.style.height = `${stageHeight.value}px`;
    }
  }

  totalPages.value = Math.max(1, Math.ceil(totalColumns / cols));
  currentPage.value = clamp(currentPage.value, 0, totalPages.value - 1);
}

function findHighlightElement(highlightId: string): HTMLElement | null {
  const root = articleEl.value;
  if (!root) return null;
  const marks = root.querySelectorAll<HTMLElement>("mark.reader-highlight[data-highlight-id]");
  for (let i = 0; i < marks.length; i += 1) {
    if (marks[i].dataset.highlightId === highlightId) {
      return marks[i];
    }
  }
  return null;
}

function findSnippetElement(snippet: string): HTMLElement | null {
  const root = articleEl.value;
  if (!root) return null;
  const needle = normalizeSnippet(snippet);
  if (needle.length < 2) return null;
  const shortNeedle = needle.slice(0, 18);
  const blocks = root.querySelectorAll<HTMLElement>(BLOCK_SELECTOR);
  for (let i = 0; i < blocks.length; i += 1) {
    const text = (blocks[i].textContent ?? "").replace(/\s+/g, " ").trim();
    if (text.includes(needle) || (shortNeedle.length >= 6 && text.includes(shortNeedle))) {
      return blocks[i];
    }
  }
  return null;
}

function locateElementPage(target: HTMLElement): number {
  const el = scrollEl.value;
  if (!el || !isPaginated.value) return 0;
  const scrollRect = el.getBoundingClientRect();
  const rects = target.getClientRects();
  const firstRect = rects.length > 0 ? rects[0] : target.getBoundingClientRect();
  const offsetX = firstRect.left - scrollRect.left + el.scrollLeft + 2;
  return clamp(Math.floor(offsetX / getPageStride()), 0, Math.max(0, totalPages.value - 1));
}

function isElementVisible(target: HTMLElement, container: HTMLElement): boolean {
  if (!isPaginated.value) {
    return target.getBoundingClientRect().bottom > container.getBoundingClientRect().top + 12;
  }
  return locateElementPage(target) === currentPage.value;
}

function revealElement(target: HTMLElement) {
  if (!isPaginated.value) {
    target.scrollIntoView({ behavior: "smooth", block: "center" });
    return;
  }
  const pageIdx = locateElementPage(target);
  if (pageIdx !== currentPage.value) {
    goToPage(pageIdx, false);
  }
}

function captureSnapshot(): ScrollSnapshot {
  const el = scrollEl.value;
  const root = articleEl.value;
  if (!el || !root) {
    return { scrollRatio: 0, anchorSnippet: "" };
  }

  let anchorSnippet = "";
  const scrollRect = el.getBoundingClientRect();
  const blocks = root.querySelectorAll<HTMLElement>(BLOCK_SELECTOR);

  if (isPaginated.value) {
    for (let i = 0; i < blocks.length; i += 1) {
      const rect = blocks[i].getClientRects()[0] ?? blocks[i].getBoundingClientRect();
      if (rect.right > scrollRect.left + 4 && rect.left < scrollRect.right - 4) {
        const text = normalizeSnippet(blocks[i].textContent ?? "");
        if (text.length >= 2) {
          anchorSnippet = text;
          break;
        }
      }
    }
    const ratio = ratioForPage(currentPage.value, totalPages.value);
    lastKnownRatio = ratio;
    if (anchorSnippet) lastKnownSnippet = anchorSnippet;
    return { scrollRatio: ratio, anchorSnippet };
  }

  const maxScroll = el.scrollHeight - el.clientHeight;
  const ratio = maxScroll <= 0 ? 0 : clamp(el.scrollTop / maxScroll, 0, 1);
  for (let i = 0; i < blocks.length; i += 1) {
    if (blocks[i].getBoundingClientRect().bottom > scrollRect.top + 8) {
      const text = normalizeSnippet(blocks[i].textContent ?? "");
      if (text.length >= 2) {
        anchorSnippet = text;
        break;
      }
    }
  }
  lastKnownRatio = ratio;
  if (anchorSnippet) lastKnownSnippet = anchorSnippet;
  return { scrollRatio: ratio, anchorSnippet };
}

function goToPage(targetIdx: number, commit = true, fromUser = false) {
  if (!isPaginated.value) return;
  const clamped = clamp(targetIdx, 0, Math.max(0, totalPages.value - 1));
  applyIntegerPageScroll(clamped);
  const snap = captureSnapshot();
  if (snap.anchorSnippet) {
    lastKnownSnippet = snap.anchorSnippet;
  }
  emit("dismissSelectionUi");
  emitPageState(commit);
  if (fromUser) {
    emit("userTurnPage");
  }
}

async function restorePaginatedPosition(params: {
  highlightId?: string | null;
  anchorId?: string | null;
  anchorSnippet?: string;
  scrollRatio: number;
  alignEnd?: boolean;
}): Promise<ScrollSnapshot> {
  computePageGeometry();
  await nextTick();
  measurePaginationColumns();

  let targetPage = 0;
  if (params.alignEnd) {
    targetPage = Math.max(0, totalPages.value - 1);
  } else {
    let targetEl: HTMLElement | null = null;
    if (params.highlightId) {
      targetEl = findHighlightElement(params.highlightId);
    }
    if (!targetEl && params.anchorId) {
      const byId = document.getElementById(params.anchorId);
      if (byId && articleEl.value?.contains(byId)) {
        targetEl = byId;
      }
    }
    if (!targetEl && params.anchorSnippet) {
      targetEl = findSnippetElement(params.anchorSnippet);
    }
    if (targetEl) {
      targetPage = locateElementPage(targetEl);
    } else {
      const ratio = Number.isFinite(params.scrollRatio) ? clamp(params.scrollRatio, 0, 1) : 0;
      targetPage = totalPages.value <= 1 ? 0 : Math.round(ratio * (totalPages.value - 1));
    }
  }

  applyIntegerPageScroll(targetPage);
  const snap = captureSnapshot();
  emitPageState(false);
  return snap;
}

function schedulePaginatedRelayout(preserveSnippet: string, preserveRatio: number) {
  if (resizeRafId !== null) {
    window.cancelAnimationFrame(resizeRafId);
  }
  resizeRafId = window.requestAnimationFrame(async () => {
    resizeRafId = null;
    if (!isPaginated.value || !props.chapter) return;
    await restorePaginatedPosition({
      anchorSnippet: preserveSnippet,
      scrollRatio: preserveRatio,
    });
  });
}

function handleMediaSettled(event: Event) {
  if (!isPaginated.value || !props.chapter) return;
  if (!(event.target instanceof HTMLImageElement)) return;
  if (imageRelayoutTimer !== null) {
    window.clearTimeout(imageRelayoutTimer);
  }
  imageRelayoutTimer = window.setTimeout(() => {
    imageRelayoutTimer = null;
    if (!isPaginated.value || !props.chapter) return;
    schedulePaginatedRelayout(lastKnownSnippet, lastKnownRatio);
  }, IMAGE_RELAYOUT_DEBOUNCE_MS);
}

function turnPageBy(direction: 1 | -1, fromUser = false): "turned" | "chapter" | "end" {
  if (!isPaginated.value) return "end";
  if (direction > 0) {
    if (currentPage.value + 1 < totalPages.value) {
      goToPage(currentPage.value + 1, true, fromUser);
      return "turned";
    }
    if (props.hasNext) {
      emit("dismissSelectionUi");
      emit("wheelNextChapter");
      if (fromUser) emit("userTurnPage");
      return "chapter";
    }
    return "end";
  }

  if (currentPage.value > 0) {
    goToPage(currentPage.value - 1, true, fromUser);
    return "turned";
  }
  if (props.hasPrev) {
    emit("dismissSelectionUi");
    emit("wheelPrevChapter");
    if (fromUser) emit("userTurnPage");
    return "chapter";
  }
  return "end";
}

function pageBy(direction: 1 | -1, fromUser = true) {
  if (isPaginated.value) {
    turnPageBy(direction, fromUser);
    return;
  }
  const el = scrollEl.value;
  if (!el) return;
  const step = Math.max(120, Math.round(el.clientHeight * 0.88));
  if (direction > 0 && el.scrollTop + el.clientHeight >= el.scrollHeight - EDGE_EPSILON) {
    if (props.hasNext) emit("nextChapter");
    return;
  }
  if (direction < 0 && el.scrollTop <= EDGE_EPSILON) {
    if (props.hasPrev) emit("prevChapter");
    return;
  }
  el.scrollBy({ top: direction * step, behavior: "smooth" });
}

function isAtChapterEnd(): boolean {
  if (isPaginated.value) {
    return currentPage.value + 1 >= totalPages.value;
  }
  const el = scrollEl.value;
  if (!el) return true;
  return el.scrollTop + el.clientHeight >= el.scrollHeight - EDGE_EPSILON;
}

function normalizeWheelDeltaY(event: WheelEvent, container: HTMLElement): number {
  if (event.deltaMode === WheelEvent.DOM_DELTA_LINE) {
    return event.deltaY * LINE_DELTA_PX;
  }
  if (event.deltaMode === WheelEvent.DOM_DELTA_PAGE) {
    return event.deltaY * (container.clientHeight || 600);
  }
  return event.deltaY;
}

function handleScrollMove() {
  const el = scrollEl.value;
  if (!el) return;

  if (isPaginated.value) {
    // 禁止任何非脚本横向滚动造成半页漂移
    if (!applyingPageScroll) {
      const expected = currentPage.value * getPageStride();
      if (Math.abs(el.scrollLeft - expected) > 0.5 || el.scrollTop !== 0) {
        applyingPageScroll = true;
        el.scrollLeft = expected;
        el.scrollTop = 0;
        applyingPageScroll = false;
      }
    }
    return;
  }

  const current = el.scrollTop;
  if (Math.abs(current - lastScrollTop) > 0.5) {
    lastScrollTop = current;
    lastScrollMoveAt = performance.now();
    emit("dismissSelectionUi");
    if (chargeDir !== null || edgeHint.value !== null) {
      resetEdgeCharge();
    }
  }
}

function triggerWheelSwitch(direction: EdgeDirection, now: number) {
  resetEdgeCharge();
  cooldownUntil = now + SWITCH_COOLDOWN_MS;
  emit("dismissSelectionUi");
  if (direction === "prev") {
    emit("wheelPrevChapter");
  } else {
    emit("wheelNextChapter");
  }
}

function handleWheel(event: WheelEvent) {
  if (event.target instanceof Element && event.target.closest("[data-reader-overlay]")) {
    return;
  }
  const el = scrollEl.value;
  if (!el || props.loading || props.wheelSwitchDisabled || !props.chapter) {
    resetEdgeCharge();
    return;
  }

  if (event.ctrlKey || event.altKey || event.metaKey) {
    resetEdgeCharge();
    return;
  }

  if (event.deltaY === 0 || Math.abs(event.deltaY) <= Math.abs(event.deltaX)) {
    return;
  }

  const now = performance.now();
  if (isPaginated.value) {
    if (now < paginatedWheelUntil) {
      return;
    }
    paginatedWheelUntil = now + PAGINATED_WHEEL_THROTTLE_MS;
    turnPageBy(event.deltaY > 0 ? 1 : -1, true);
    return;
  }

  if (now < cooldownUntil) {
    return;
  }

  const deltaY = normalizeWheelDeltaY(event, el);
  const direction: EdgeDirection = deltaY > 0 ? "next" : "prev";

  const isShortChapter = el.scrollHeight <= el.clientHeight + EDGE_EPSILON;
  const atTop = isShortChapter || el.scrollTop <= EDGE_EPSILON;
  const atBottom = isShortChapter || el.scrollTop + el.clientHeight >= el.scrollHeight - EDGE_EPSILON;

  const canSwitch =
    (direction === "prev" && atTop && props.hasPrev) ||
    (direction === "next" && atBottom && props.hasNext);

  if (!canSwitch) {
    resetEdgeCharge();
    return;
  }

  // 反方向滚动时立即清空原蓄力状态并隐藏提示，不直接切入反向蓄力
  if (chargeDir !== null && chargeDir !== direction) {
    resetEdgeCharge();
    return;
  }

  // 惯性锁：容器刚发生真实滚动位移后的 260ms 内不计入边缘蓄力
  if (lastScrollMoveAt > 0 && now - lastScrollMoveAt < INERTIA_LOCK_MS) {
    return;
  }

  const absDelta = Math.abs(deltaY);
  if (absDelta >= DISCRETE_DELTA_THRESHOLD) {
    if (chargeDir === direction && (discreteTicks >= 1 || edgeHint.value === direction)) {
      triggerWheelSwitch(direction, now);
      return;
    }
    chargeDir = direction;
    discreteTicks = 1;
    smoothDelta = 0;
    edgeHint.value = direction;
    scheduleChargeReset();
    return;
  }

  if (chargeDir !== direction) {
    chargeDir = direction;
    discreteTicks = 0;
    smoothDelta = 0;
  }
  smoothDelta += absDelta;
  if (smoothDelta >= TOUCHPAD_TRIGGER_DELTA) {
    triggerWheelSwitch(direction, now);
    return;
  }
  if (smoothDelta >= TOUCHPAD_HINT_DELTA) {
    edgeHint.value = direction;
  }
  scheduleChargeReset();
}

function handleTapArea(event: MouseEvent) {
  if (isPaginated.value && wrapEl.value) {
    const rect = wrapEl.value.getBoundingClientRect();
    if (rect.width > 0) {
      const relX = (event.clientX - rect.left) / rect.width;
      if (relX <= TAP_ZONE_RATIO) {
        turnPageBy(-1, true);
        return;
      }
      if (relX >= 1 - TAP_ZONE_RATIO) {
        turnPageBy(1, true);
        return;
      }
    }
  }
  if (event.clientY > (props.miniMode ? 28 : 48)) {
    emit("centerClick");
  }
}

function handleContentClick(event: MouseEvent) {
  if (suppressNextClick) {
    suppressNextClick = false;
    return;
  }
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

  const highlightMark = target.closest<HTMLElement>("mark.reader-highlight[data-highlight-id]");
  if (highlightMark && highlightMark.dataset.highlightId) {
    event.stopPropagation();
    emit("highlightClick", {
      id: highlightMark.dataset.highlightId,
      rect: highlightMark.getBoundingClientRect(),
    });
    return;
  }

  emit("dismissSelectionUi");
  handleTapArea(event);
}

function handleWrapClick(event: MouseEvent) {
  if (suppressNextClick) {
    suppressNextClick = false;
    return;
  }
  const target = event.target;
  if (!(target instanceof HTMLElement)) return;
  if (target.closest("[data-reader-overlay]")) return;
  if (articleEl.value && articleEl.value.contains(target)) return;
  if (target.closest("button, a, input, textarea, select")) return;

  const selection = window.getSelection();
  if (selection && selection.toString().trim().length > 0) {
    return;
  }

  emit("dismissSelectionUi");
  handleTapArea(event);
}

function scheduleSelectionInspect() {
  if (selectionTimer !== null) {
    window.clearTimeout(selectionTimer);
  }
  selectionTimer = window.setTimeout(() => {
    selectionTimer = null;
    const root = articleEl.value;
    if (!root || props.wheelSwitchDisabled || props.loading) {
      return;
    }
    const sel = window.getSelection();
    const anchor = extractSelectionAnchor(root, sel);
    if (anchor) {
      suppressNextClick = true;
      window.setTimeout(() => {
        suppressNextClick = false;
      }, 60);
      emit("selectionPresenceChange", true);
      emit("textSelected", anchor);
    } else {
      emit("selectionPresenceChange", false);
    }
  }, 0);
}

function handleDocumentSelectionChange() {
  const root = articleEl.value;
  if (!root) {
    emit("selectionPresenceChange", false);
    return;
  }
  const sel = window.getSelection();
  const hasActive =
    Boolean(sel && !sel.isCollapsed && sel.rangeCount > 0 && sel.toString().trim().length > 0) &&
    root.contains(sel!.getRangeAt(0).commonAncestorContainer);
  emit("selectionPresenceChange", hasActive);
  if (!hasActive && sel?.isCollapsed) {
    // 选区折叠时仅通知关闭普通划词工具条，避免打断净化确认或已有高亮批注编辑
    emit("selectionCleared");
  }
}

function syncHighlights() {
  if (!articleEl.value) return;
  applyHighlightsToDom(articleEl.value, props.highlights);
}

watch(
  () => [props.chapter, props.chapterRenderSeq, props.highlights] as const,
  () => {
    syncHighlights();
  },
  { flush: "post" },
);

watch(
  () => [props.loading, props.wheelSwitchDisabled, props.chapter] as const,
  () => {
    resetEdgeCharge();
    lastScrollTop = scrollEl.value?.scrollTop ?? 0;
  },
);

watch(
  () =>
    [
      props.layoutKey,
      props.contentWidth,
      props.pagePaddingX,
      props.miniMode,
      props.stealthCodeMode,
    ] as const,
  () => {
    if (!isPaginated.value || !props.chapter) return;
    const snap = captureSnapshot();
    schedulePaginatedRelayout(snap.anchorSnippet || lastKnownSnippet, snap.scrollRatio || lastKnownRatio);
  },
);

defineExpose({
  scrollEl,
  pageBy,
  turnPageBy,
  goToPage,
  restorePaginatedPosition,
  captureSnapshot,
  revealElement,
  isElementVisible,
  isAtChapterEnd,
  syncHighlights,
});

onMounted(() => {
  const el = scrollEl.value;
  const wrap = wrapEl.value;
  if (wrap) {
    wrap.addEventListener("wheel", handleWheel, { passive: true });
    resizeObserver = new ResizeObserver(() => {
      if (!isPaginated.value || !props.chapter) return;
      schedulePaginatedRelayout(lastKnownSnippet, lastKnownRatio);
    });
    resizeObserver.observe(wrap);
  }
  if (el) {
    lastScrollTop = el.scrollTop;
    el.addEventListener("scroll", handleScrollMove, { passive: true });
    // img 的 load/error 不冒泡，需在捕获阶段监听以便翻页模式下插图解码后防抖保位重排
    el.addEventListener("load", handleMediaSettled, true);
    el.addEventListener("error", handleMediaSettled, true);
    if (isPaginated.value) {
      computePageGeometry();
    }
    emit("mounted", el);
  }
  document.addEventListener("selectionchange", handleDocumentSelectionChange);
  syncHighlights();
});

onBeforeUnmount(() => {
  const el = scrollEl.value;
  const wrap = wrapEl.value;
  resetEdgeCharge();
  if (selectionTimer !== null) {
    window.clearTimeout(selectionTimer);
    selectionTimer = null;
  }
  if (imageRelayoutTimer !== null) {
    window.clearTimeout(imageRelayoutTimer);
    imageRelayoutTimer = null;
  }
  if (resizeRafId !== null) {
    window.cancelAnimationFrame(resizeRafId);
    resizeRafId = null;
  }
  resizeObserver?.disconnect();
  resizeObserver = null;
  document.removeEventListener("selectionchange", handleDocumentSelectionChange);
  if (wrap) {
    wrap.removeEventListener("wheel", handleWheel);
  }
  if (el) {
    el.removeEventListener("scroll", handleScrollMove);
    el.removeEventListener("load", handleMediaSettled, true);
    el.removeEventListener("error", handleMediaSettled, true);
  }
  emit("unmounted", el);
});
</script>

<template>
  <div
    ref="wrapEl"
    class="reader-canvas-wrap"
    :class="{ 'is-paginated-wrap': isPaginated }"
    @click="handleWrapClick"
    @mouseup="scheduleSelectionInspect"
  >
    <main
      ref="scrollEl"
      class="reader-scroll"
      :class="{
        'is-scrollbar-hidden': scrollbarHidden && !isPaginated,
        'is-paginated': isPaginated,
      }"
      :style="paginatedScrollStyle"
    >
      <div v-if="loading && !chapter" class="reader-state">正在加载章节…</div>

      <div v-else-if="error && !chapter" class="reader-state">
        <p class="state-text">{{ error }}</p>
        <button type="button" class="btn" @click="emit('retry')">重新加载</button>
      </div>

      <article
        v-else-if="chapter"
        :key="`${chapter.bookId}:${chapter.chapterIndex}:${chapterRenderSeq}`"
        ref="articleEl"
        class="reader-article"
        :class="{
          'is-fading': loading,
          'is-paginated': isPaginated,
          'is-mini': miniMode,
          'is-stealth-code': isStealthCode,
        }"
        :style="paginatedArticleStyle"
        @click="handleContentClick"
      >
        <!-- TXT 单章段落渲染 -->
        <template v-if="chapter.format === 'txt'">
          <header v-if="!isStealthCode && !miniMode" class="chapter-header">
            <div class="chapter-kicker">
              <span>CHAPTER {{ String(chapter.chapterIndex + 1).padStart(2, "0") }}</span>
              <span v-if="chapter.totalChapters > 1" class="chapter-kicker-sep">·</span>
              <span v-if="chapter.totalChapters > 1">{{ chapter.chapterIndex + 1 }} / {{ chapter.totalChapters }}</span>
            </div>
            <h1 class="chapter-heading">{{ chapter.title }}</h1>
            <span class="chapter-rule" aria-hidden="true" />
          </header>
          <h1 v-else class="chapter-heading">
            {{ isStealthCode ? `// ${chapter.title}` : chapter.title }}
          </h1>
          <div class="txt-body">
            <p v-for="(para, idx) in chapter.paragraphs ?? []" :key="idx" class="txt-paragraph">
              {{ para }}
            </p>
          </div>
        </template>

        <!-- EPUB 经 Rust 白名单净化的安全 HTML 片段 -->
        <template v-else>
          <div v-if="isStealthCode" class="stealth-comment-head">// {{ chapter.title }}</div>
          <div class="epub-body" v-html="chapter.html ?? ''" />
        </template>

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

        <div ref="dualSpacerEl" class="dual-tail-spacer" aria-hidden="true" />
      </article>

      <div v-else class="reader-state">暂无可阅读章节</div>
    </main>

    <Transition name="edge-hint">
      <div
        v-if="!isPaginated && edgeHint"
        class="edge-switch-hint"
        :class="[
          edgeHint === 'prev' ? 'is-top' : 'is-bottom',
          { 'is-below-topbar': edgeHint === 'prev' && topBarVisible },
        ]"
        role="status"
        aria-live="polite"
      >
        <ArrowUp v-if="edgeHint === 'prev'" :size="13" :stroke-width="1.6" class="edge-hint-icon" />
        <ArrowDown v-else :size="13" :stroke-width="1.6" class="edge-hint-icon" />
        <span>{{ edgeHint === "prev" ? "继续向上滚动返回上一章" : "继续向下滚动进入下一章" }}</span>
      </div>
    </Transition>

    <slot name="overlay" />
  </div>
</template>

<style scoped>
.reader-canvas-wrap {
  position: relative;
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  overflow: hidden;
  background-color: var(--bg-reader);
}

.reader-canvas-wrap.is-paginated-wrap {
  padding: var(--safe-top) var(--safe-right) var(--safe-bottom) var(--safe-left);
}

/* 高刷流畅度红线：滚动容器严禁 backdrop-filter、filter blur 与重阴影 */
.reader-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  overscroll-behavior-y: contain;
  scrollbar-gutter: stable;
  background-color: var(--bg-reader);
  contain: layout style paint;
}

/* 翻页模式完全禁用原生滚动，仅通过脚本写入整数页 scrollLeft 防止半页漂移 */
.reader-scroll.is-paginated {
  flex: 0 0 auto;
  margin-left: auto;
  margin-right: auto;
  overflow: hidden;
  scrollbar-gutter: auto;
  contain: layout paint;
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
  padding: calc(var(--titlebar-height) + var(--safe-top) + 38px)
    calc(var(--reader-page-padding-x) + var(--safe-right)) calc(84px + var(--safe-bottom))
    calc(var(--reader-page-padding-x) + var(--safe-left));
  font-family: var(--reader-font-family);
  font-size: var(--reader-font-size);
  font-weight: var(--reader-font-weight);
  line-height: var(--reader-line-height);
  color: var(--text-primary);
  user-select: text;
  transition: opacity 120ms ease;
}

.reader-article.is-paginated {
  max-width: none;
  margin: 0;
  padding: 0;
  column-fill: auto;
}

/* 摸鱼小窗局部紧凑排版：仅覆写表现样式，绝不修改用户持久化排版配置 */
.reader-article.is-mini {
  max-width: none;
  padding: 12px;
  font-size: max(12px, calc(var(--reader-font-size) - 3px));
  line-height: 1.65;
}

.reader-article.is-paginated.is-mini {
  padding: 0;
}

.reader-article.is-mini .chapter-heading {
  margin-bottom: 14px;
  font-size: 1.15em;
}

.reader-article.is-mini .chapter-nav {
  margin-top: 20px;
  padding-top: 12px;
}

/* 摸鱼小窗等宽代码伪装样式：纯 CSS 计数器行号不污染文本选区与复制，章节标题以 // 注释展示 */
.reader-article.is-stealth-code {
  font-family: Consolas, "Cascadia Code", "Cascadia Mono", ui-monospace, monospace;
  font-size: 12.5px;
  line-height: 1.5;
  letter-spacing: 0;
  counter-reset: stealth-line;
}

.reader-article.is-stealth-code .chapter-heading,
.reader-article.is-stealth-code .stealth-comment-head {
  position: relative;
  padding-left: 38px;
  margin: 0 0 8px;
  font-size: 12.5px;
  font-weight: 400;
  line-height: 1.5;
  letter-spacing: 0;
  color: var(--text-secondary);
  counter-increment: stealth-line;
}

.reader-article.is-stealth-code .txt-paragraph,
.reader-article.is-stealth-code .epub-body :deep(p),
.reader-article.is-stealth-code .epub-body :deep(h1),
.reader-article.is-stealth-code .epub-body :deep(h2),
.reader-article.is-stealth-code .epub-body :deep(h3),
.reader-article.is-stealth-code .epub-body :deep(h4),
.reader-article.is-stealth-code .epub-body :deep(li) {
  position: relative;
  padding-left: 38px;
  margin: 0 0 6px;
  text-indent: 0;
  text-align: left;
  counter-increment: stealth-line;
}

.reader-article.is-stealth-code .epub-body :deep(h1),
.reader-article.is-stealth-code .epub-body :deep(h2),
.reader-article.is-stealth-code .epub-body :deep(h3),
.reader-article.is-stealth-code .epub-body :deep(h4) {
  font-size: 12.5px;
  font-weight: 500;
  color: var(--text-secondary);
}

.reader-article.is-stealth-code .epub-body :deep(blockquote) {
  margin: 6px 0;
  padding: 0;
  border-left: none;
}

.reader-article.is-stealth-code .chapter-heading::before,
.reader-article.is-stealth-code .stealth-comment-head::before,
.reader-article.is-stealth-code .txt-paragraph::before,
.reader-article.is-stealth-code .epub-body :deep(p)::before,
.reader-article.is-stealth-code .epub-body :deep(h1)::before,
.reader-article.is-stealth-code .epub-body :deep(h2)::before,
.reader-article.is-stealth-code .epub-body :deep(h3)::before,
.reader-article.is-stealth-code .epub-body :deep(h4)::before,
.reader-article.is-stealth-code .epub-body :deep(li)::before {
  content: counter(stealth-line);
  position: absolute;
  left: 0;
  top: 0;
  width: 28px;
  padding-right: 6px;
  text-align: right;
  color: var(--text-muted);
  font-size: 11px;
  line-height: inherit;
  font-variant-numeric: tabular-nums;
  border-right: 1px solid var(--border-subtle);
  user-select: none;
  pointer-events: none;
}

.reader-article.is-paginated .chapter-header,
.reader-article.is-paginated .chapter-heading,
.reader-article.is-paginated .epub-body :deep(h1),
.reader-article.is-paginated .epub-body :deep(h2),
.reader-article.is-paginated .epub-body :deep(h3),
.reader-article.is-paginated .epub-body :deep(h4) {
  break-inside: avoid;
  break-after: avoid;
}

.reader-article.is-paginated .txt-paragraph,
.reader-article.is-paginated .epub-body :deep(p),
.reader-article.is-paginated .epub-body :deep(blockquote),
.reader-article.is-paginated .epub-body :deep(li) {
  orphans: 2;
  widows: 2;
}

.reader-article.is-paginated .epub-body :deep(img),
.reader-article.is-paginated .epub-body :deep(figure),
.reader-article.is-paginated .epub-body :deep(table),
.reader-article.is-paginated .epub-body :deep(pre),
.reader-article.is-paginated .chapter-nav {
  break-inside: avoid;
}

.reader-article.is-paginated .epub-body :deep(img) {
  max-height: calc(var(--page-stage-height, 560px) - 24px);
}

.reader-article.is-paginated .chapter-nav {
  margin-top: 32px;
  padding-top: 16px;
}

.dual-tail-spacer {
  display: none;
  width: 100%;
  height: 1px;
  pointer-events: none;
  user-select: none;
}

.reader-article :deep(.is-tts-speaking) {
  background-color: var(--mark-bg);
  color: var(--mark-text);
  border-radius: 3px;
}

.reader-article :deep(mark.reader-highlight) {
  color: inherit;
  border-radius: 2px;
  padding: 0;
  cursor: pointer;
}

.reader-article :deep(mark.reader-highlight.is-amber) {
  background-color: var(--hl-amber);
}

.reader-article :deep(mark.reader-highlight.is-sage) {
  background-color: var(--hl-sage);
}

.reader-article :deep(mark.reader-highlight.is-rose) {
  background-color: var(--hl-rose);
}

.reader-article :deep(mark.reader-highlight.is-amber.has-note) {
  text-decoration: underline dotted var(--hl-amber-line);
  text-underline-offset: 3px;
  text-decoration-thickness: 1px;
}

.reader-article :deep(mark.reader-highlight.is-sage.has-note) {
  text-decoration: underline dotted var(--hl-sage-line);
  text-underline-offset: 3px;
  text-decoration-thickness: 1px;
}

.reader-article :deep(mark.reader-highlight.is-rose.has-note) {
  text-decoration: underline dotted var(--hl-rose-line);
  text-underline-offset: 3px;
  text-decoration-thickness: 1px;
}

.reader-article.is-fading {
  opacity: 0.55;
}

.edge-switch-hint {
  position: absolute;
  left: 50%;
  z-index: var(--z-popover);
  transform: translate(-50%, 0);
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 7px 16px;
  border: 1px solid var(--glass-border);
  border-radius: var(--radius-pill);
  background-color: var(--glass-bg-reader);
  backdrop-filter: var(--glass-filter);
  -webkit-backdrop-filter: var(--glass-filter);
  box-shadow: var(--shadow-float), var(--glass-inner-border);
  overflow: hidden;
  color: var(--text-primary);
  font-family: var(--font-ui);
  font-size: 12.5px;
  font-weight: 500;
  line-height: 1.3;
  white-space: nowrap;
  pointer-events: none;
  user-select: none;
  transition: opacity 150ms ease, transform 150ms ease;
}

.edge-switch-hint.is-top {
  top: calc(18px + var(--safe-top));
}

.edge-switch-hint.is-top.is-below-topbar {
  top: calc(var(--titlebar-height) + var(--safe-top) + 12px);
}

.edge-switch-hint.is-bottom {
  bottom: calc(18px + var(--safe-bottom));
}

.edge-hint-icon {
  flex-shrink: 0;
  color: var(--accent);
}

.edge-hint-enter-from,
.edge-hint-leave-to {
  opacity: 0;
}

.edge-switch-hint.is-top.edge-hint-enter-from,
.edge-switch-hint.is-top.edge-hint-leave-to {
  transform: translate(-50%, -6px);
}

.edge-switch-hint.is-bottom.edge-hint-enter-from,
.edge-switch-hint.is-bottom.edge-hint-leave-to {
  transform: translate(-50%, 6px);
}

/* 刊物级章节页眉：精致眉题 + 优雅字距 + 短横线分隔 */
.chapter-header {
  display: flex;
  flex-direction: column;
  gap: 10px;
  margin: 0 0 36px;
}

.chapter-kicker {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  font-family: var(--font-ui);
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.14em;
  text-transform: uppercase;
  font-variant-numeric: tabular-nums;
  color: var(--text-muted);
  user-select: none;
}

.chapter-kicker-sep {
  opacity: 0.65;
}

.chapter-heading {
  margin: 0 0 32px;
  font-size: 1.44em;
  font-weight: 600;
  line-height: 1.38;
  letter-spacing: 0.04em;
  color: var(--text-primary);
}

.chapter-header .chapter-heading {
  margin: 0;
}

.chapter-rule {
  display: block;
  width: 36px;
  height: 2px;
  margin-top: 8px;
  border-radius: var(--radius-pill);
  background-color: var(--accent-warm);
  opacity: 0.72;
}

.reader-article.is-paginated .chapter-header {
  margin-bottom: 26px;
  gap: 8px;
}

.txt-paragraph {
  margin: 0 0 var(--reader-paragraph-spacing);
  text-indent: var(--reader-first-line-indent);
  text-align: justify;
  letter-spacing: 0.015em;
  word-break: break-word;
  overflow-wrap: anywhere;
}

.epub-body :deep(h1),
.epub-body :deep(h2),
.epub-body :deep(h3),
.epub-body :deep(h4) {
  margin: 1.5em 0 0.85em;
  line-height: 1.38;
  font-weight: 600;
  letter-spacing: 0.03em;
  color: var(--text-primary);
  text-indent: 0;
}

.epub-body :deep(h1) {
  margin-top: 0;
  padding-bottom: 14px;
  border-bottom: 1px solid var(--border-subtle);
  font-size: 1.44em;
}

.epub-body :deep(h2) {
  font-size: 1.24em;
}

.epub-body :deep(h3) {
  font-size: 1.1em;
}

.epub-body :deep(p) {
  margin: 0 0 var(--reader-paragraph-spacing);
  text-indent: var(--reader-first-line-indent);
  text-align: justify;
  letter-spacing: 0.015em;
  word-break: break-word;
  overflow-wrap: anywhere;
}

.epub-body :deep(blockquote) {
  margin: 1.2em 0;
  padding: 10px 16px;
  border-left: 3px solid var(--accent-warm);
  border-radius: 0 var(--radius-sm) var(--radius-sm) 0;
  background-color: var(--bg-hover);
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
  margin: 24px auto;
  border-radius: var(--radius-sm);
  box-shadow: var(--shadow-card);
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
  padding-top: 26px;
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
  padding: 0 20px;
  border-radius: var(--radius-pill);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-elevated);
  box-shadow: var(--shadow-subtle);
  color: var(--text-primary);
  font-weight: 500;
  transition:
    background-color var(--transition-fast),
    border-color var(--transition-fast),
    transform var(--transition-fast),
    box-shadow var(--transition-fast);
}

.chapter-nav-btn:hover:not(:disabled) {
  background-color: var(--bg-elevated);
  border-color: var(--border-strong);
  transform: translateY(-1px);
  box-shadow: var(--shadow-card);
}

.chapter-nav-btn:disabled {
  color: var(--text-muted);
  opacity: 0.42;
  cursor: not-allowed;
  box-shadow: none;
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

@media (max-width: 639px) {
  .reader-scroll {
    scrollbar-gutter: auto;
  }

  .reader-article:not(.is-paginated):not(.is-mini) {
    padding: calc(var(--titlebar-height) + var(--safe-top) + 24px)
      calc(clamp(16px, var(--reader-page-padding-x), 24px) + var(--safe-right))
      calc(88px + var(--safe-bottom))
      calc(clamp(16px, var(--reader-page-padding-x), 24px) + var(--safe-left));
  }

  .chapter-nav {
    margin-top: 40px;
    padding-top: 20px;
  }

  .chapter-nav-btn {
    padding: 0 16px;
  }
}
</style>
