<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { ArrowDown, ArrowUp, ChevronLeft, ChevronRight } from "lucide-vue-next";
import type { BookHighlight, ChapterContent, PageTurnMode, ReadingMode } from "@/types";
import type { ScrollSnapshot } from "@/composables/useScrollProgress";
import {
  canUseMouseDrag,
  classifyTapZone,
  usePageTurn,
  type ActiveTurnStyle,
  type TurnBoundaryKind,
  type TurnDirection,
  type TurnFrameInfo,
} from "@/composables/usePageTurn";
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
const MOBILE_PAGE_TOP_INSET = 14;
const MOBILE_PAGE_BOTTOM_INSET = 16;
const MINI_PAGE_INSET = 12;
const IMAGE_RELAYOUT_DEBOUNCE_MS = 120;
const SINGLE_COL_GAP = 40;
const DUAL_COL_GAP = 48;
const CURL_MAX_ROTATE_DEG = 95;
const SLIDE_UNDERLAY_PARALLAX = 0.18;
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
  pageTurnMode?: PageTurnMode;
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
const turnOverlayEl = ref<HTMLElement | null>(null);
const leafFaceEl = ref<HTMLElement | null>(null);
const leafCloneHostEl = ref<HTMLElement | null>(null);
const curlBackEl = ref<HTMLElement | null>(null);
const underlayShadowEl = ref<HTMLElement | null>(null);
const leafFrontShadeEl = ref<HTMLElement | null>(null);
const edgeHint = ref<EdgeDirection | null>(null);

const isPaginated = computed(() => {
  if (props.pageTurnMode !== undefined) {
    return props.pageTurnMode !== "scroll";
  }
  return props.readingMode !== "scroll";
});
const activeTurnStyle = computed<ActiveTurnStyle>(() =>
  props.pageTurnMode === "curl" ? "curl" : "slide",
);
const animationsEnabled = computed(
  () => props.pageTurnMode === "slide" || props.pageTurnMode === "curl",
);
const isStealthCode = computed(() => Boolean(props.miniMode && props.stealthCodeMode));

const wrapInnerWidth = ref(760);
const wrapInnerHeight = ref(600);
const stageWidth = ref(760);
const stageHeight = ref(600);
const stageTopInset = ref(PAGE_TOP_INSET);
const stageBottomInset = ref(PAGE_BOTTOM_INSET);
const columnWidth = ref(760);
const columnGap = ref(SINGLE_COL_GAP);
const effectiveColumns = ref<1 | 2>(1);
const currentPage = ref(0);
const totalPages = ref(1);

// 双层翻页过渡层显示与跨章底层控制状态（仅在起止切换 2 次，零每帧重渲染）
const turnOverlayVisible = ref(false);
const hideUnderlayContent = ref(false);
const leafIsBlankChapter = ref(false);
const turnChapterHint = ref("");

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
let chapterRevealFallbackTimer: number | null = null;
let lastKnownRatio = 0;
let lastKnownSnippet = "";
let lastKnownBlockIndex: number | undefined;
let lastKnownCharOffset = 0;
let turnOriginPage = 0;
let turnTargetPage = 0;
let turnFromUser = false;
let mouseDragActive = false;

const paginatedScrollStyle = computed(() => {
  if (!isPaginated.value) return undefined;
  return {
    width: `${stageWidth.value}px`,
    height: `${stageHeight.value}px`,
    marginTop: `${stageTopInset.value}px`,
    marginBottom: `${stageBottomInset.value}px`,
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
  return Math.max(1, Math.floor(columnWidth.value) + Math.floor(columnGap.value));
}

function getPageStride(): number {
  return Math.floor(getColumnStride() * effectiveColumns.value);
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
  const isCompactMobile = !isMini && wrapWidth < 640;
  const cols: 1 | 2 =
    !isMini && props.readingMode === "paginated-dual" && wrapWidth >= DUAL_MIN_VIEWPORT_WIDTH ? 2 : 1;
  const gap = Math.floor(cols === 2 ? DUAL_COL_GAP : SINGLE_COL_GAP);
  const topInset = isMini
    ? MINI_PAGE_INSET
    : isCompactMobile
      ? MOBILE_PAGE_TOP_INSET
      : PAGE_TOP_INSET;
  const bottomInset = isMini
    ? MINI_PAGE_INSET
    : isCompactMobile
      ? MOBILE_PAGE_BOTTOM_INSET
      : PAGE_BOTTOM_INSET;
  const sidePad = isMini
    ? MINI_PAGE_INSET
    : isCompactMobile
      ? Math.max(16, Math.min(Math.floor(props.pagePaddingX), Math.min(40, Math.floor(wrapWidth * 0.12))))
      : Math.max(24, Math.min(Math.floor(props.pagePaddingX), Math.floor(wrapWidth * 0.1)));
  const availWidth = Math.floor(Math.max(isMini ? 180 : 260, wrapWidth - sidePad * 2));
  const nextHeight = Math.floor(Math.max(isMini ? 100 : 180, wrapHeight - topInset - bottomInset));

  let nextColWidth: number;
  let nextStageWidth: number;
  if (cols === 1) {
    nextColWidth = Math.floor(
      Math.max(isMini ? 180 : 240, Math.min(Math.floor(props.contentWidth), availWidth)),
    );
    nextStageWidth = nextColWidth;
  } else {
    const desiredDual = Math.floor(props.contentWidth) * 2 + gap;
    const boundedDual = Math.min(desiredDual, availWidth);
    nextColWidth = Math.max(180, Math.floor((boundedDual - gap) / 2));
    nextStageWidth = nextColWidth * 2 + gap;
  }

  wrapInnerWidth.value = wrapWidth;
  wrapInnerHeight.value = wrapHeight;
  effectiveColumns.value = cols;
  columnGap.value = gap;
  columnWidth.value = nextColWidth;
  stageWidth.value = nextStageWidth;
  stageHeight.value = nextHeight;
  stageTopInset.value = topInset;
  stageBottomInset.value = bottomInset;
}

function applyIntegerPageScroll(targetIdx: number) {
  const el = scrollEl.value;
  const clamped = clamp(targetIdx, 0, Math.max(0, totalPages.value - 1));
  currentPage.value = clamped;
  if (!el || !isPaginated.value) return;
  applyingPageScroll = true;
  el.scrollLeft = Math.floor(clamped * getPageStride());
  el.scrollTop = 0;
  applyingPageScroll = false;
}

function setUnderlayScrollLeft(pageIdx: number) {
  const el = scrollEl.value;
  if (!el || !isPaginated.value) return;
  const clamped = clamp(pageIdx, 0, Math.max(0, totalPages.value - 1));
  applyingPageScroll = true;
  el.scrollLeft = Math.floor(clamped * getPageStride());
  el.scrollTop = 0;
  applyingPageScroll = false;
}

function clearChapterRevealFallback() {
  if (chapterRevealFallbackTimer !== null) {
    window.clearTimeout(chapterRevealFallbackTimer);
    chapterRevealFallbackTimer = null;
  }
}

function isReducedMotionPreferred(): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") return false;
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

function clearLeafClone() {
  if (leafCloneHostEl.value) {
    leafCloneHostEl.value.textContent = "";
  }
  if (scrollEl.value) {
    scrollEl.value.style.transform = "";
  }
  if (leafFaceEl.value) {
    leafFaceEl.value.style.transform = "";
    leafFaceEl.value.style.opacity = "";
  }
  if (curlBackEl.value) {
    curlBackEl.value.style.transform = "";
    curlBackEl.value.style.opacity = "0";
  }
  if (underlayShadowEl.value) {
    underlayShadowEl.value.style.transform = "";
    underlayShadowEl.value.style.opacity = "0";
  }
  if (leafFrontShadeEl.value) {
    leafFrontShadeEl.value.style.opacity = "0";
  }
}

function mountLeafCloneForPage(pageIdx: number): boolean {
  const host = leafCloneHostEl.value;
  const sourceArticle = articleEl.value;
  if (!host || !sourceArticle) return false;

  const clone = sourceArticle.cloneNode(true) as HTMLElement;
  clone.removeAttribute("id");
  const withIds = clone.querySelectorAll("[id]");
  for (let i = 0; i < withIds.length; i += 1) {
    withIds[i].removeAttribute("id");
  }
  const offsetPx = Math.floor(clamp(pageIdx, 0, Math.max(0, totalPages.value - 1)) * getPageStride());
  clone.style.transform = `translate3d(-${offsetPx}px, 0, 0)`;
  clone.style.willChange = "auto";
  clone.style.pointerEvents = "none";

  host.textContent = "";
  host.appendChild(clone);
  return true;
}

/** 每帧仅写入 GPU 合成属性（transform / opacity），零 Vue 响应式重渲染、稳跑 120Hz */
function renderTurnFrame(info: TurnFrameInfo) {
  const leafFace = leafFaceEl.value;
  const curlBack = curlBackEl.value;
  const shadow = underlayShadowEl.value;
  const frontShade = leafFrontShadeEl.value;
  const underlayScroll = scrollEl.value;
  if (!leafFace) return;

  const width = Math.max(120, Math.floor(wrapInnerWidth.value || wrapEl.value?.clientWidth || stageWidth.value));
  const p = clamp(info.progress, 0, 1);

  if (info.style === "slide") {
    const shift = info.direction === "next" ? -Math.floor(width * p) : -Math.floor(width * (1 - p));
    leafFace.style.transform = `translate3d(${shift}px, 0, 0)`;
    leafFace.style.opacity = "1";

    if (curlBack) {
      curlBack.style.opacity = "0";
    }
    if (frontShade) {
      frontShade.style.opacity = "0";
    }
    if (shadow) {
      const edgeX = info.direction === "next" ? Math.floor(width * (1 - p)) : Math.floor(width * p);
      const alpha = clamp(Math.sin(p * Math.PI) * 0.55, 0, 0.55);
      shadow.style.transform = `translate3d(${edgeX}px, 0, 0)`;
      shadow.style.opacity = alpha.toFixed(3);
    }
    if (underlayScroll && !hideUnderlayContent.value) {
      const parallax =
        info.direction === "next"
          ? Math.floor(width * SLIDE_UNDERLAY_PARALLAX * (1 - p))
          : Math.floor(width * SLIDE_UNDERLAY_PARALLAX * p);
      underlayScroll.style.transform = `translate3d(${parallax}px, 0, 0)`;
    }
    return;
  }

  // curl（左右仿真）：严格锚定左侧书脊 transform-origin: 0% 50%，在 perspective(1800px) 内从 0deg 偏转至 -95deg
  const openAmount = info.direction === "next" ? p : 1 - p;
  const angleDeg = -CURL_MAX_ROTATE_DEG * openAmount;
  const rad = (Math.abs(angleDeg) * Math.PI) / 180;
  const perspectivePx = 1800;
  const projectedRatio =
    (Math.cos(rad) * perspectivePx) / Math.max(420, perspectivePx - width * Math.sin(rad));
  const edgeX = clamp(Math.floor(width * projectedRatio), 0, width);

  const leafOpacity = openAmount > 0.78 ? clamp(1 - (openAmount - 0.78) / 0.22, 0, 1) : 1;
  leafFace.style.transform = `translate3d(0, 0, 0) rotateY(${angleDeg.toFixed(3)}deg)`;
  leafFace.style.opacity = leafOpacity.toFixed(3);

  if (frontShade) {
    const frontAlpha = clamp(Math.sin(openAmount * Math.PI * 0.9) * 0.65, 0, 0.65);
    frontShade.style.opacity = frontAlpha.toFixed(3);
  }

  if (curlBack) {
    const wave = Math.sin(openAmount * Math.PI);
    const scaleX = clamp(0.28 + wave * 0.82, 0.2, 1.1);
    const backAlpha = clamp(wave * 0.95, 0, 0.95);
    curlBack.style.transform = `translate3d(${Math.floor(edgeX - 42)}px, 0, 0) scaleX(${scaleX.toFixed(3)})`;
    curlBack.style.opacity = backAlpha.toFixed(3);
  }

  if (shadow) {
    const shadowAlpha = clamp(Math.sin(openAmount * Math.PI * 0.92) * 0.82, 0, 0.82);
    shadow.style.transform = `translate3d(${edgeX}px, 0, 0)`;
    shadow.style.opacity = shadowAlpha.toFixed(3);
  }

  if (underlayScroll) {
    underlayScroll.style.transform = "";
  }
}

const pageTurn = usePageTurn({
  isEnabled: () =>
    isPaginated.value &&
    animationsEnabled.value &&
    Boolean(props.chapter) &&
    !props.loading &&
    !props.wheelSwitchDisabled,
  getTurnStyle: () => activeTurnStyle.value,
  getViewportWidth: () => wrapInnerWidth.value || wrapEl.value?.clientWidth || stageWidth.value,
  resolveBoundary: (direction: TurnDirection): TurnBoundaryKind => {
    if (direction === "next") {
      if (currentPage.value + 1 < totalPages.value) return "page";
      return props.hasNext ? "chapter" : "blocked";
    }
    if (currentPage.value > 0) return "page";
    return props.hasPrev ? "chapter" : "blocked";
  },
  isReducedMotion: isReducedMotionPreferred,
  onBeginTurn: (direction, _style, boundaryKind, explicitTargetPage) => {
    clearChapterRevealFallback();
    turnOriginPage = currentPage.value;
    if (boundaryKind === "page") {
      turnTargetPage =
        explicitTargetPage !== undefined
          ? clamp(explicitTargetPage, 0, Math.max(0, totalPages.value - 1))
          : direction === "next"
            ? clamp(currentPage.value + 1, 0, Math.max(0, totalPages.value - 1))
            : clamp(currentPage.value - 1, 0, Math.max(0, totalPages.value - 1));
    } else {
      turnTargetPage = currentPage.value;
    }

    if (boundaryKind === "chapter" && direction === "prev") {
      // 首页向前跨章：底层保持当前首页，表层以简洁同色纸页从左盖入
      clearLeafClone();
      leafIsBlankChapter.value = true;
      hideUnderlayContent.value = false;
      turnChapterHint.value = "返回上一章末页";
      turnOverlayVisible.value = true;
      return true;
    }

    const leafPageIdx =
      direction === "next" ? turnOriginPage : boundaryKind === "page" ? turnTargetPage : turnOriginPage;
    if (!mountLeafCloneForPage(leafPageIdx)) {
      return false;
    }

    leafIsBlankChapter.value = false;
    if (boundaryKind === "chapter" && direction === "next") {
      hideUnderlayContent.value = true;
      turnChapterHint.value = "进入下一章";
    } else if (boundaryKind === "blocked") {
      hideUnderlayContent.value = true;
      turnChapterHint.value = direction === "next" ? "已是全书末页" : "已是全书首页";
    } else {
      hideUnderlayContent.value = false;
      turnChapterHint.value = "";
      if (direction === "next") {
        setUnderlayScrollLeft(turnTargetPage);
      } else {
        setUnderlayScrollLeft(turnOriginPage);
      }
    }

    turnOverlayVisible.value = true;
    emit("dismissSelectionUi");
    return true;
  },
  onFrame: renderTurnFrame,
  onCommitTurn: (direction, boundaryKind, explicitTargetPage) => {
    const fromUser = turnFromUser;
    turnFromUser = false;

    if (boundaryKind === "chapter") {
      clearChapterRevealFallback();
      chapterRevealFallbackTimer = window.setTimeout(() => {
        chapterRevealFallbackTimer = null;
        hideUnderlayContent.value = false;
      }, 600);
      emit("dismissSelectionUi");
      if (direction === "next") {
        emit("wheelNextChapter");
      } else {
        emit("wheelPrevChapter");
      }
      if (fromUser) emit("userTurnPage");
      return;
    }

    const resolvedTarget =
      explicitTargetPage !== undefined
        ? clamp(explicitTargetPage, 0, Math.max(0, totalPages.value - 1))
        : turnTargetPage;
    applyIntegerPageScroll(resolvedTarget);
    const snap = captureSnapshot();
    if (snap.anchorSnippet) {
      lastKnownSnippet = snap.anchorSnippet;
    }
    emit("dismissSelectionUi");
    emitPageState(true);
    if (fromUser) {
      emit("userTurnPage");
    }
  },
  onCancelTurn: () => {
    turnFromUser = false;
    hideUnderlayContent.value = false;
    applyIntegerPageScroll(turnOriginPage);
  },
  onSettleEnd: () => {
    clearLeafClone();
    turnOverlayVisible.value = false;
    leafIsBlankChapter.value = false;
    turnChapterHint.value = "";
    if (chapterRevealFallbackTimer === null) {
      hideUnderlayContent.value = false;
    }
  },
});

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

function locateRangePage(range: Range): number | null {
  const el = scrollEl.value;
  if (!el || !isPaginated.value) return null;
  const scrollRect = el.getBoundingClientRect();
  const rects = range.getClientRects();
  const firstRect = rects.length > 0 ? rects[0] : range.getBoundingClientRect();
  if (!firstRect || (firstRect.width === 0 && firstRect.height === 0)) {
    return null;
  }
  const offsetX = firstRect.left - scrollRect.left + el.scrollLeft + 2;
  return clamp(Math.floor(offsetX / getPageStride()), 0, Math.max(0, totalPages.value - 1));
}

function locateBlockCharOffsetPage(block: HTMLElement, charOffset: number): number {
  if (charOffset > 0 && typeof document.createTreeWalker === "function") {
    let remaining = charOffset;
    const walker = document.createTreeWalker(block, NodeFilter.SHOW_TEXT);
    let node = walker.nextNode();
    while (node) {
      const len = node.textContent?.length ?? 0;
      if (len > 0) {
        if (remaining < len) {
          try {
            const range = document.createRange();
            range.setStart(node, remaining);
            range.setEnd(node, Math.min(len, remaining + 1));
            const byRange = locateRangePage(range);
            if (byRange !== null) return byRange;
          } catch {
            // 回退至块定位
          }
          break;
        }
        remaining -= len;
      }
      node = walker.nextNode();
    }
  }
  return locateElementPage(block);
}

function computeCharOffsetInBlock(block: HTMLElement, targetNode: Node, nodeOffset: number): number {
  if (!block.contains(targetNode) || typeof document.createTreeWalker !== "function") {
    return 0;
  }
  let acc = 0;
  const walker = document.createTreeWalker(block, NodeFilter.SHOW_TEXT);
  let node = walker.nextNode();
  while (node) {
    if (node === targetNode) {
      return acc + Math.max(0, nodeOffset);
    }
    acc += node.textContent?.length ?? 0;
    node = walker.nextNode();
  }
  return 0;
}

function detectVisibleCaretPoint(scrollRect: DOMRect): { node: Node; offset: number } | null {
  const doc = document as Document & {
    caretRangeFromPoint?: (x: number, y: number) => Range | null;
    caretPositionFromPoint?: (x: number, y: number) => { offsetNode: Node; offset: number } | null;
  };
  const probes: [number, number][] = [
    [scrollRect.left + 12, scrollRect.top + 12],
    [scrollRect.left + 24, scrollRect.top + 28],
    [scrollRect.left + Math.min(48, scrollRect.width * 0.2), scrollRect.top + 48],
  ];
  for (const [px, py] of probes) {
    try {
      if (typeof doc.caretPositionFromPoint === "function") {
        const pos = doc.caretPositionFromPoint(px, py);
        if (pos?.offsetNode && pos.offsetNode.nodeType === Node.TEXT_NODE) {
          return { node: pos.offsetNode, offset: pos.offset };
        }
      } else if (typeof doc.caretRangeFromPoint === "function") {
        const range = doc.caretRangeFromPoint(px, py);
        if (range?.startContainer && range.startContainer.nodeType === Node.TEXT_NODE) {
          return { node: range.startContainer, offset: range.startOffset };
        }
      }
    } catch {
      // 忽略部分 WebView 无效坐标异常
    }
  }
  return null;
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
    if (animationsEnabled.value) {
      const dir: TurnDirection = pageIdx > currentPage.value ? "next" : "prev";
      turnFromUser = false;
      const res = pageTurn.triggerAnimatedTurn(dir, pageIdx);
      if (res === "animated") {
        return;
      }
    }
    goToPage(pageIdx, true, false);
  }
}

function captureSnapshot(): ScrollSnapshot {
  const el = scrollEl.value;
  const root = articleEl.value;
  if (!el || !root) {
    return { scrollRatio: 0, anchorSnippet: "" };
  }

  let anchorSnippet = "";
  let blockIndex: number | undefined;
  let charOffset = 0;
  const scrollRect = el.getBoundingClientRect();
  const blocks = root.querySelectorAll<HTMLElement>(BLOCK_SELECTOR);

  const caret = detectVisibleCaretPoint(scrollRect);
  if (caret && root.contains(caret.node)) {
    const caretEl = caret.node.parentElement?.closest<HTMLElement>(BLOCK_SELECTOR);
    if (caretEl) {
      for (let i = 0; i < blocks.length; i += 1) {
        if (blocks[i] === caretEl) {
          blockIndex = i;
          charOffset = computeCharOffsetInBlock(caretEl, caret.node, caret.offset);
          const text = normalizeSnippet(caretEl.textContent ?? "");
          if (text.length >= 2) {
            anchorSnippet = text;
          }
          break;
        }
      }
    }
  }

  if (isPaginated.value) {
    if (blockIndex === undefined) {
      for (let i = 0; i < blocks.length; i += 1) {
        const rects = blocks[i].getClientRects();
        let hit = false;
        for (let r = 0; r < rects.length; r += 1) {
          if (rects[r].right > scrollRect.left + 4 && rects[r].left < scrollRect.right - 4) {
            hit = true;
            break;
          }
        }
        if (!hit) {
          const rect = blocks[i].getBoundingClientRect();
          hit = rect.right > scrollRect.left + 4 && rect.left < scrollRect.right - 4;
        }
        if (hit) {
          const text = normalizeSnippet(blocks[i].textContent ?? "");
          if (text.length >= 2) {
            anchorSnippet = text;
            blockIndex = i;
            break;
          }
        }
      }
    }
    const ratio = ratioForPage(currentPage.value, totalPages.value);
    lastKnownRatio = ratio;
    if (anchorSnippet) lastKnownSnippet = anchorSnippet;
    if (blockIndex !== undefined) {
      lastKnownBlockIndex = blockIndex;
      lastKnownCharOffset = charOffset;
    }
    return { scrollRatio: ratio, anchorSnippet, blockIndex, charOffset };
  }

  const maxScroll = el.scrollHeight - el.clientHeight;
  const ratio = maxScroll <= 0 ? 0 : clamp(el.scrollTop / maxScroll, 0, 1);
  if (blockIndex === undefined) {
    for (let i = 0; i < blocks.length; i += 1) {
      if (blocks[i].getBoundingClientRect().bottom > scrollRect.top + 8) {
        const text = normalizeSnippet(blocks[i].textContent ?? "");
        if (text.length >= 2) {
          anchorSnippet = text;
          blockIndex = i;
          break;
        }
      }
    }
  }
  lastKnownRatio = ratio;
  if (anchorSnippet) lastKnownSnippet = anchorSnippet;
  if (blockIndex !== undefined) {
    lastKnownBlockIndex = blockIndex;
    lastKnownCharOffset = charOffset;
  }
  return { scrollRatio: ratio, anchorSnippet, blockIndex, charOffset };
}

function goToPage(targetIdx: number, commit = true, fromUser = false) {
  if (!isPaginated.value) return;
  pageTurn.abort();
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
  blockIndex?: number;
  charOffset?: number;
  scrollRatio: number;
  alignEnd?: boolean;
}): Promise<ScrollSnapshot> {
  pageTurn.abort();
  clearChapterRevealFallback();
  hideUnderlayContent.value = false;
  computePageGeometry();
  await nextTick();
  measurePaginationColumns();

  let targetPage = 0;
  if (params.alignEnd) {
    targetPage = Math.max(0, totalPages.value - 1);
  } else {
    let targetEl: HTMLElement | null = null;
    let resolvedByBlockAnchor = false;
    if (params.highlightId) {
      targetEl = findHighlightElement(params.highlightId);
    }
    if (!targetEl && params.anchorId) {
      const byId = document.getElementById(params.anchorId);
      if (byId && articleEl.value?.contains(byId)) {
        targetEl = byId;
      }
    }
    if (!targetEl && typeof params.blockIndex === "number" && params.blockIndex >= 0 && articleEl.value) {
      const blocks = articleEl.value.querySelectorAll<HTMLElement>(BLOCK_SELECTOR);
      const block = blocks[params.blockIndex];
      if (block) {
        targetPage = locateBlockCharOffsetPage(block, params.charOffset ?? 0);
        resolvedByBlockAnchor = true;
      }
    }
    if (!resolvedByBlockAnchor && !targetEl && params.anchorSnippet) {
      targetEl = findSnippetElement(params.anchorSnippet);
    }
    if (!resolvedByBlockAnchor) {
      if (targetEl) {
        targetPage = locateElementPage(targetEl);
      } else {
        const ratio = Number.isFinite(params.scrollRatio) ? clamp(params.scrollRatio, 0, 1) : 0;
        targetPage = totalPages.value <= 1 ? 0 : Math.round(ratio * (totalPages.value - 1));
      }
    }
  }

  applyIntegerPageScroll(targetPage);
  const snap = captureSnapshot();
  emitPageState(false);
  return snap;
}

function schedulePaginatedRelayout(
  preserveSnippet: string,
  preserveRatio: number,
  preserveBlockIndex?: number,
  preserveCharOffset = 0,
) {
  if (resizeRafId !== null) {
    window.cancelAnimationFrame(resizeRafId);
  }
  resizeRafId = window.requestAnimationFrame(async () => {
    resizeRafId = null;
    if (!isPaginated.value || !props.chapter) return;
    await restorePaginatedPosition({
      anchorSnippet: preserveSnippet,
      blockIndex: preserveBlockIndex,
      charOffset: preserveCharOffset,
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
    schedulePaginatedRelayout(
      lastKnownSnippet,
      lastKnownRatio,
      lastKnownBlockIndex,
      lastKnownCharOffset,
    );
  }, IMAGE_RELAYOUT_DEBOUNCE_MS);
}

function turnPageBy(
  direction: 1 | -1,
  fromUser = false,
  options?: { animated?: boolean },
): "turned" | "chapter" | "end" {
  if (!isPaginated.value) return "end";
  const wantAnimated = options?.animated ?? animationsEnabled.value;
  const turnDir: TurnDirection = direction > 0 ? "next" : "prev";

  if (direction > 0) {
    if (currentPage.value + 1 < totalPages.value) {
      if (wantAnimated) {
        turnFromUser = fromUser;
        if (pageTurn.triggerAnimatedTurn(turnDir) === "animated") {
          return "turned";
        }
      }
      goToPage(currentPage.value + 1, true, fromUser);
      return "turned";
    }
    if (props.hasNext) {
      if (wantAnimated) {
        turnFromUser = fromUser;
        if (pageTurn.triggerAnimatedTurn(turnDir) === "animated") {
          return "chapter";
        }
      }
      emit("dismissSelectionUi");
      emit("wheelNextChapter");
      if (fromUser) emit("userTurnPage");
      return "chapter";
    }
    return "end";
  }

  if (currentPage.value > 0) {
    if (wantAnimated) {
      turnFromUser = fromUser;
      if (pageTurn.triggerAnimatedTurn(turnDir) === "animated") {
        return "turned";
      }
    }
    goToPage(currentPage.value - 1, true, fromUser);
    return "turned";
  }
  if (props.hasPrev) {
    if (wantAnimated) {
      turnFromUser = fromUser;
      if (pageTurn.triggerAnimatedTurn(turnDir) === "animated") {
        return "chapter";
      }
    }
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

function hasActiveTextSelection(): boolean {
  const sel = window.getSelection();
  return Boolean(sel && !sel.isCollapsed && sel.toString().trim().length > 0);
}

function isGestureBlockedTarget(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) return false;
  return Boolean(target.closest("button, a, input, textarea, select, [data-reader-overlay]"));
}

function handleTouchStart(event: TouchEvent) {
  if (!isPaginated.value || !animationsEnabled.value || props.wheelSwitchDisabled || props.loading) {
    return;
  }
  if (event.touches.length !== 1) {
    pageTurn.abort();
    return;
  }
  if (isGestureBlockedTarget(event.target) || hasActiveTextSelection()) {
    return;
  }
  const touch = event.touches[0];
  turnFromUser = true;
  pageTurn.beginPointer(touch.clientX, touch.clientY, "touch");
}

function handleTouchMove(event: TouchEvent) {
  if (event.touches.length !== 1) return;
  if (hasActiveTextSelection()) {
    if (pageTurn.phase.value === "dragging") {
      pageTurn.abort();
    }
    return;
  }
  const touch = event.touches[0];
  const locked = pageTurn.movePointer(touch.clientX, touch.clientY, "touch");
  if (locked) {
    // 仅在突破 10px 死区并锁定横向手势后阻止默认滚动，保障长按划词与系统选词菜单零干扰
    event.preventDefault();
  }
}

function handleTouchEnd(event: TouchEvent) {
  const touch = event.changedTouches[0];
  if (!touch) {
    pageTurn.endPointer(0, "touch", true);
    return;
  }
  pageTurn.endPointer(touch.clientX, "touch", event.type === "touchcancel");
}

/** 仅在移动端窄屏（< 640px）支持鼠标左键拖拽预览；桌面宽屏严禁抢占原生左键划词 */
function handleWrapMouseDown(event: MouseEvent) {
  if (event.button !== 0) return;
  if (!isPaginated.value || !animationsEnabled.value || props.wheelSwitchDisabled || props.loading) {
    return;
  }
  const viewportWidth = wrapEl.value?.clientWidth ?? window.innerWidth;
  if (!canUseMouseDrag(viewportWidth)) {
    return;
  }
  if (isGestureBlockedTarget(event.target) || hasActiveTextSelection()) {
    return;
  }
  mouseDragActive = true;
  turnFromUser = true;
  pageTurn.beginPointer(event.clientX, event.clientY, "mouse");
}

function handleWindowMouseMove(event: MouseEvent) {
  if (!mouseDragActive) return;
  const locked = pageTurn.movePointer(event.clientX, event.clientY, "mouse");
  if (locked) {
    event.preventDefault();
  }
}

function handleWindowMouseUp(event: MouseEvent) {
  if (!mouseDragActive) return;
  mouseDragActive = false;
  pageTurn.endPointer(event.clientX, "mouse", false);
}

function handleTapArea(event: MouseEvent) {
  if (isPaginated.value && wrapEl.value) {
    const rect = wrapEl.value.getBoundingClientRect();
    if (rect.width > 0) {
      const relX = (event.clientX - rect.left) / rect.width;
      const zone = classifyTapZone(relX);
      if (zone === "prev") {
        turnPageBy(-1, true);
        return;
      }
      if (zone === "next") {
        turnPageBy(1, true);
        return;
      }
      emit("centerClick");
      return;
    }
  }
  if (event.clientY > (props.miniMode ? 28 : 48)) {
    emit("centerClick");
  }
}

function handleContentClick(event: MouseEvent) {
  if (suppressNextClick || pageTurn.shouldSuppressClick()) {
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
  if (suppressNextClick || pageTurn.shouldSuppressClick()) {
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
    if (props.wheelSwitchDisabled) {
      pageTurn.abort();
    }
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
    pageTurn.abort();
    const snap = captureSnapshot();
    schedulePaginatedRelayout(
      snap.anchorSnippet || lastKnownSnippet,
      snap.scrollRatio || lastKnownRatio,
      snap.blockIndex ?? lastKnownBlockIndex,
      snap.blockIndex !== undefined ? (snap.charOffset ?? 0) : lastKnownCharOffset,
    );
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
    wrap.addEventListener("touchstart", handleTouchStart, { passive: true });
    wrap.addEventListener("touchmove", handleTouchMove, { passive: false });
    wrap.addEventListener("touchend", handleTouchEnd, { passive: true });
    wrap.addEventListener("touchcancel", handleTouchEnd, { passive: true });
    wrap.addEventListener("mousedown", handleWrapMouseDown);
    resizeObserver = new ResizeObserver(() => {
      if (!isPaginated.value || !props.chapter) return;
      pageTurn.abort();
      schedulePaginatedRelayout(
        lastKnownSnippet,
        lastKnownRatio,
        lastKnownBlockIndex,
        lastKnownCharOffset,
      );
    });
    resizeObserver.observe(wrap);
  }
  window.addEventListener("mousemove", handleWindowMouseMove, { passive: false });
  window.addEventListener("mouseup", handleWindowMouseUp);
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
  mouseDragActive = false;
  resetEdgeCharge();
  pageTurn.abort();
  clearChapterRevealFallback();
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
  window.removeEventListener("mousemove", handleWindowMouseMove);
  window.removeEventListener("mouseup", handleWindowMouseUp);
  if (wrap) {
    wrap.removeEventListener("wheel", handleWheel);
    wrap.removeEventListener("touchstart", handleTouchStart);
    wrap.removeEventListener("touchmove", handleTouchMove);
    wrap.removeEventListener("touchend", handleTouchEnd);
    wrap.removeEventListener("touchcancel", handleTouchEnd);
    wrap.removeEventListener("mousedown", handleWrapMouseDown);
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
    :class="{
      'is-paginated-wrap': isPaginated,
      'is-turn-active': turnOverlayVisible,
    }"
    @click="handleWrapClick"
    @mouseup="scheduleSelectionInspect"
  >
    <div class="paginated-stage" :class="{ 'is-paginated-stage': isPaginated }">
      <div
        v-if="isPaginated && hideUnderlayContent && turnChapterHint"
        class="page-chapter-underlay"
        aria-hidden="true"
      >
        <span class="page-chapter-hint-text">{{ turnChapterHint }}</span>
      </div>

      <main
        ref="scrollEl"
        class="reader-scroll"
        :class="{
          'is-scrollbar-hidden': scrollbarHidden && !isPaginated,
          'is-paginated': isPaginated,
          'is-underlay-hidden': isPaginated && hideUnderlayContent,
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

      <!-- 120Hz GPU 加速双层翻页过渡层（静态壳 v-show，静止态 display:none 零开销，翻页期仅动 transform/opacity） -->
      <div
        v-show="isPaginated && turnOverlayVisible"
        ref="turnOverlayEl"
        class="page-turn-overlay"
        :class="[`is-${pageTurn.activeStyle.value}`, `is-${pageTurn.activeDirection.value}`]"
        aria-hidden="true"
      >
        <div ref="underlayShadowEl" class="page-underlay-shadow" />
        <div class="page-leaf-shell">
          <div ref="leafFaceEl" class="page-leaf-face">
            <div v-show="leafIsBlankChapter" class="page-chapter-leaf-hint">
              <span class="page-chapter-hint-text">{{ turnChapterHint }}</span>
            </div>
            <div v-show="!leafIsBlankChapter" class="page-leaf-viewport" :style="paginatedScrollStyle">
              <div ref="leafCloneHostEl" class="page-leaf-clone-host" />
            </div>
            <div ref="leafFrontShadeEl" class="page-leaf-front-shade" />
          </div>
          <div ref="curlBackEl" class="page-curl-back">
            <div class="page-curl-crease" />
          </div>
        </div>
      </div>
    </div>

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

.reader-canvas-wrap.is-turn-active {
  user-select: none;
  -webkit-user-select: none;
}

.paginated-stage {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  width: 100%;
}

.paginated-stage.is-paginated-stage {
  position: relative;
  height: 100%;
  overflow: hidden;
  background-color: var(--bg-reader);
}

.reader-scroll.is-underlay-hidden {
  visibility: hidden;
}

.page-chapter-underlay {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  background-color: var(--bg-reader);
  pointer-events: none;
  user-select: none;
}

.page-chapter-hint-text {
  font-family: var(--font-ui);
  font-size: 13px;
  font-weight: 500;
  letter-spacing: 0.04em;
  color: var(--text-muted);
}

/* 120Hz GPU 翻页双层过渡舞台：仅驱动 transform / opacity，严禁 backdrop-filter 与 layout 重排 */
.page-turn-overlay {
  position: absolute;
  inset: 0;
  z-index: 4;
  overflow: hidden;
  pointer-events: none;
  user-select: none;
  contain: layout style paint;
}

.page-underlay-shadow {
  position: absolute;
  top: 0;
  bottom: 0;
  left: 0;
  width: 96px;
  background: linear-gradient(
    90deg,
    rgba(0, 0, 0, 0.24) 0%,
    rgba(0, 0, 0, 0.1) 38%,
    rgba(0, 0, 0, 0) 100%
  );
  opacity: 0;
  will-change: transform, opacity;
  pointer-events: none;
}

.page-leaf-shell {
  position: absolute;
  inset: 0;
  perspective: 1800px;
  perspective-origin: 50% 50%;
  transform-style: preserve-3d;
  pointer-events: none;
}

.page-leaf-face {
  position: absolute;
  inset: 0;
  background-color: var(--bg-reader);
  transform-origin: 0% 50%;
  backface-visibility: hidden;
  -webkit-backface-visibility: hidden;
  will-change: transform, opacity;
  overflow: hidden;
  box-shadow: 2px 0 12px rgba(0, 0, 0, 0.08);
}

.page-leaf-viewport {
  margin-left: auto;
  margin-right: auto;
  overflow: hidden;
  background-color: var(--bg-reader);
}

.page-leaf-clone-host {
  width: 100%;
  height: 100%;
  overflow: visible;
}

.page-chapter-leaf-hint {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  background-color: var(--bg-reader);
}

/* 纸页表层弯曲受光微渐变 */
.page-leaf-front-shade {
  position: absolute;
  inset: 0;
  background: linear-gradient(
    90deg,
    rgba(0, 0, 0, 0) 64%,
    rgba(0, 0, 0, 0.045) 88%,
    rgba(0, 0, 0, 0.11) 100%
  );
  opacity: 0;
  will-change: opacity;
  pointer-events: none;
}

/* 仿真卷边背面微透光层 + 折痕高光线（自动适配素白 / 羊皮 / 护眼 / 墨夜四套纸色） */
.page-curl-back {
  position: absolute;
  top: 0;
  bottom: 0;
  left: 0;
  width: 42px;
  transform-origin: 100% 50%;
  background: linear-gradient(
    90deg,
    rgba(0, 0, 0, 0) 0%,
    color-mix(in srgb, var(--bg-reader) 86%, var(--text-primary) 14%) 22%,
    color-mix(in srgb, var(--bg-reader) 95%, #ffffff 5%) 68%,
    color-mix(in srgb, var(--bg-reader) 82%, var(--text-primary) 18%) 100%
  );
  box-shadow: -8px 0 18px rgba(0, 0, 0, 0.14);
  opacity: 0;
  will-change: transform, opacity;
  pointer-events: none;
}

.page-curl-crease {
  position: absolute;
  top: 0;
  bottom: 0;
  right: 1px;
  width: 2px;
  background: linear-gradient(
    90deg,
    rgba(255, 255, 255, 0.55) 0%,
    rgba(0, 0, 0, 0.12) 100%
  );
}

:global([data-theme="ink"]) .page-underlay-shadow {
  background: linear-gradient(
    90deg,
    rgba(0, 0, 0, 0.52) 0%,
    rgba(0, 0, 0, 0.22) 42%,
    rgba(0, 0, 0, 0) 100%
  );
}

:global([data-theme="ink"]) .page-curl-crease {
  background: linear-gradient(
    90deg,
    rgba(255, 255, 255, 0.18) 0%,
    rgba(0, 0, 0, 0.35) 100%
  );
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
