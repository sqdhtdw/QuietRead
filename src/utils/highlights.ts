import type { BookHighlight, HighlightColor } from "@/types";

export const HIGHLIGHT_COLOR_OPTIONS: { value: HighlightColor; label: string; bgVar: string; lineVar: string }[] = [
  { value: "amber", label: "淡麦黄", bgVar: "var(--hl-amber)", lineVar: "var(--hl-amber-line)" },
  { value: "sage", label: "淡竹青", bgVar: "var(--hl-sage)", lineVar: "var(--hl-sage-line)" },
  { value: "rose", label: "淡藕粉", bgVar: "var(--hl-rose)", lineVar: "var(--hl-rose-line)" },
];

const CONTEXT_LENGTH = 32;
const HIGHLIGHT_SELECTOR = "mark.reader-highlight[data-highlight-id]";
const EXCLUDED_CONTAINER_SELECTOR = ".chapter-nav, .dual-tail-spacer";

interface TextSegment {
  node: Text;
  start: number;
  end: number;
}

interface OccupiedSpan {
  start: number;
  end: number;
}

export interface SelectionAnchor {
  quoteText: string;
  displayText: string;
  prefixContext: string;
  suffixContext: string;
  rect: DOMRect;
}

function isInsideExcluded(node: Node, root: HTMLElement): boolean {
  let current: Node | null = node instanceof Element ? node : node.parentElement;
  while (current && current !== root) {
    if (current instanceof Element && current.matches(EXCLUDED_CONTAINER_SELECTOR)) {
      return true;
    }
    current = current.parentElement;
  }
  return false;
}

function collectTextSegments(articleEl: HTMLElement): { fullText: string; segments: TextSegment[] } {
  const walker = document.createTreeWalker(articleEl, NodeFilter.SHOW_TEXT);
  const segments: TextSegment[] = [];
  const parts: string[] = [];
  let cursor = 0;

  let current = walker.nextNode();
  while (current) {
    const textNode = current as Text;
    const value = textNode.nodeValue ?? "";
    if (value.length > 0 && !isInsideExcluded(textNode, articleEl)) {
      const start = cursor;
      cursor += value.length;
      segments.push({ node: textNode, start, end: cursor });
      parts.push(value);
    }
    current = walker.nextNode();
  }

  return { fullText: parts.join(""), segments };
}

function clamp(val: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, val));
}

function resolveVisibleSelectionRect(range: Range): DOMRect | null {
  const rect = range.getBoundingClientRect();
  if (rect.width > 0 || rect.height > 0) {
    return rect;
  }
  const list = range.getClientRects();
  for (let i = 0; i < list.length; i += 1) {
    if (list[i].width > 0 || list[i].height > 0) {
      return list[i];
    }
  }
  return null;
}

/** 将正文内的浏览器 Selection 映射到与 TreeWalker 一致的纯文本区间及前后文锚点 */
export function extractSelectionAnchor(
  articleEl: HTMLElement,
  selection: Selection | null,
): SelectionAnchor | null {
  if (!selection || selection.rangeCount === 0 || selection.isCollapsed) {
    return null;
  }
  const range = selection.getRangeAt(0);
  if (!articleEl.contains(range.startContainer) || !articleEl.contains(range.endContainer)) {
    return null;
  }
  if (isInsideExcluded(range.startContainer, articleEl) || isInsideExcluded(range.endContainer, articleEl)) {
    return null;
  }

  const { fullText, segments } = collectTextSegments(articleEl);
  let startIdx = -1;
  let endIdx = -1;

  for (let i = 0; i < segments.length; i += 1) {
    const seg = segments[i];
    let intersects = false;
    try {
      intersects = range.intersectsNode(seg.node);
    } catch {
      intersects = false;
    }
    if (!intersects) continue;

    const segLen = seg.end - seg.start;
    const localStart = seg.node === range.startContainer ? clamp(range.startOffset, 0, segLen) : 0;
    const localEnd = seg.node === range.endContainer ? clamp(range.endOffset, 0, segLen) : segLen;
    if (localEnd <= localStart) continue;

    if (startIdx === -1) {
      startIdx = seg.start + localStart;
    }
    endIdx = seg.start + localEnd;
  }

  if (startIdx < 0 || endIdx <= startIdx) {
    return null;
  }

  const quoteText = fullText.slice(startIdx, endIdx);
  const displayText = selection.toString().trim() || quoteText.trim();
  if (!quoteText.trim() || !displayText) {
    return null;
  }

  const rect = resolveVisibleSelectionRect(range);
  if (!rect) {
    return null;
  }

  return {
    quoteText,
    displayText,
    prefixContext: fullText.slice(Math.max(0, startIdx - CONTEXT_LENGTH), startIdx),
    suffixContext: fullText.slice(endIdx, Math.min(fullText.length, endIdx + CONTEXT_LENGTH)),
    rect,
  };
}

/** 安全剥离既有高亮 mark 并合并相邻文本节点，不改动原有段落或图片结构 */
export function unwrapHighlights(articleEl: HTMLElement) {
  const marks = articleEl.querySelectorAll<HTMLElement>(HIGHLIGHT_SELECTOR);
  if (marks.length === 0) return;

  const touchedParents = new Set<Node>();
  marks.forEach((mark) => {
    const parent = mark.parentNode;
    if (!parent) return;
    touchedParents.add(parent);
    while (mark.firstChild) {
      parent.insertBefore(mark.firstChild, mark);
    }
    parent.removeChild(mark);
  });

  touchedParents.forEach((parent) => {
    if (parent.isConnected) {
      parent.normalize();
    }
  });
}

function overlapsOccupied(start: number, end: number, occupied: OccupiedSpan[]): boolean {
  for (let i = 0; i < occupied.length; i += 1) {
    if (start < occupied[i].end && end > occupied[i].start) {
      return true;
    }
  }
  return false;
}

function scoreContextMatch(
  fullText: string,
  start: number,
  end: number,
  prefix: string,
  suffix: string,
): number {
  let score = 0;
  if (prefix.length > 0) {
    const maxLeft = Math.min(prefix.length, start);
    let streak = 0;
    for (let i = 1; i <= maxLeft; i += 1) {
      if (fullText.charCodeAt(start - i) === prefix.charCodeAt(prefix.length - i)) {
        streak += 1;
        score += 2;
      } else {
        break;
      }
    }
    if (streak === prefix.length) {
      score += 8;
    }
  }

  if (suffix.length > 0) {
    const maxRight = Math.min(suffix.length, fullText.length - end);
    let streak = 0;
    for (let i = 0; i < maxRight; i += 1) {
      if (fullText.charCodeAt(end + i) === suffix.charCodeAt(i)) {
        streak += 1;
        score += 2;
      } else {
        break;
      }
    }
    if (streak === suffix.length) {
      score += 8;
    }
  }

  return score;
}

function findBestMatchSpan(
  fullText: string,
  highlight: BookHighlight,
  occupied: OccupiedSpan[],
): OccupiedSpan | null {
  const quote = highlight.quoteText;
  if (!quote) return null;

  let bestStart = -1;
  let bestScore = -1;
  let from = 0;

  while (from <= fullText.length - quote.length) {
    const idx = fullText.indexOf(quote, from);
    if (idx === -1) break;
    const end = idx + quote.length;
    if (!overlapsOccupied(idx, end, occupied)) {
      const score = scoreContextMatch(
        fullText,
        idx,
        end,
        highlight.prefixContext,
        highlight.suffixContext,
      );
      if (score > bestScore) {
        bestScore = score;
        bestStart = idx;
      }
    }
    from = idx + 1;
  }

  return bestStart >= 0 ? { start: bestStart, end: bestStart + quote.length } : null;
}

/** 按前后文上下文锚点安全包裹高亮 mark 节点（绝不使用 innerHTML） */
export function applyHighlightsToDom(articleEl: HTMLElement, highlights: BookHighlight[]) {
  unwrapHighlights(articleEl);
  if (highlights.length === 0) return;

  const { fullText, segments } = collectTextSegments(articleEl);
  if (fullText.length === 0 || segments.length === 0) return;

  const occupied: OccupiedSpan[] = [];
  const nodeSlices = new Map<
    Text,
    Array<{ localStart: number; localEnd: number; highlight: BookHighlight }>
  >();

  for (let i = 0; i < highlights.length; i += 1) {
    const hl = highlights[i];
    const span = findBestMatchSpan(fullText, hl, occupied);
    if (!span) continue;
    occupied.push(span);

    for (let s = 0; s < segments.length; s += 1) {
      const seg = segments[s];
      if (seg.end <= span.start) continue;
      if (seg.start >= span.end) break;

      const localStart = Math.max(0, span.start - seg.start);
      const localEnd = Math.min(seg.end - seg.start, span.end - seg.start);
      if (localEnd <= localStart) continue;

      let list = nodeSlices.get(seg.node);
      if (!list) {
        list = [];
        nodeSlices.set(seg.node, list);
      }
      list.push({ localStart, localEnd, highlight: hl });
    }
  }

  nodeSlices.forEach((slices, textNode) => {
    slices.sort((a, b) => b.localStart - a.localStart);
    for (let i = 0; i < slices.length; i += 1) {
      const { localStart, localEnd, highlight } = slices[i];
      if (!textNode.parentNode) break;
      const tail = localEnd < textNode.length ? textNode.splitText(localEnd) : null;
      const target = localStart > 0 ? textNode.splitText(localStart) : textNode;
      const mark = document.createElement("mark");
      mark.className = highlight.note
        ? `reader-highlight is-${highlight.color} has-note`
        : `reader-highlight is-${highlight.color}`;
      mark.dataset.highlightId = highlight.id;
      target.parentNode?.insertBefore(mark, target);
      mark.appendChild(target);
      void tail;
    }
  });
}

/** 转义正则元字符，供划词一键净化生成精确字面量规则 */
export function escapeRegexLiteral(raw: string): string {
  return raw.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}
