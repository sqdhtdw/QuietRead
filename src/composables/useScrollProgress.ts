import { onBeforeUnmount, type Ref } from "vue";

export interface ScrollSnapshot {
  scrollRatio: number;
  anchorSnippet: string;
  blockIndex?: number;
  charOffset?: number;
}

interface UseScrollProgressOptions {
  containerRef: Ref<HTMLElement | null>;
  debounceMs?: number;
  onLiveChange: (snapshot: ScrollSnapshot) => void;
  onCommit: (snapshot: ScrollSnapshot) => void;
}

const BLOCK_SELECTOR = "p, h1, h2, h3, h4, h5, h6, blockquote, li";

function normalizeSnippet(raw: string): string {
  return raw.replace(/\s+/g, " ").trim().slice(0, 40);
}

export function useScrollProgress(options: UseScrollProgressOptions) {
  const debounceMs = options.debounceMs ?? 500;
  let rafId: number | null = null;
  let debounceTimer: number | null = null;
  let pendingSnapshot: ScrollSnapshot | null = null;
  let suppressUntil = 0;

  function captureSnapshot(): ScrollSnapshot {
    const el = options.containerRef.value;
    if (!el) {
      return { scrollRatio: 0, anchorSnippet: "" };
    }
    const maxScroll = el.scrollHeight - el.clientHeight;
    const scrollRatio = maxScroll <= 0 ? 0 : Math.min(1, Math.max(0, el.scrollTop / maxScroll));

    let anchorSnippet = "";
    let blockIndex: number | undefined;
    const containerTop = el.getBoundingClientRect().top;
    const blocks = el.querySelectorAll<HTMLElement>(BLOCK_SELECTOR);
    for (let i = 0; i < blocks.length; i += 1) {
      const block = blocks[i];
      const rect = block.getBoundingClientRect();
      if (rect.bottom > containerTop + 8) {
        const text = normalizeSnippet(block.textContent ?? "");
        if (text.length >= 2) {
          anchorSnippet = text;
          blockIndex = i;
          break;
        }
      }
    }

    return { scrollRatio, anchorSnippet, blockIndex, charOffset: 0 };
  }

  function handleScroll() {
    if (performance.now() < suppressUntil) return;
    if (rafId !== null) return;
    rafId = window.requestAnimationFrame(() => {
      rafId = null;
      if (performance.now() < suppressUntil) return;
      const snap = captureSnapshot();
      pendingSnapshot = snap;
      options.onLiveChange(snap);
      if (debounceTimer !== null) {
        window.clearTimeout(debounceTimer);
      }
      debounceTimer = window.setTimeout(() => {
        debounceTimer = null;
        if (pendingSnapshot) {
          const toSave = pendingSnapshot;
          pendingSnapshot = null;
          options.onCommit(toSave);
        }
      }, debounceMs);
    });
  }

  function flush() {
    if (rafId !== null) {
      window.cancelAnimationFrame(rafId);
      rafId = null;
    }
    if (debounceTimer !== null) {
      window.clearTimeout(debounceTimer);
      debounceTimer = null;
    }
    if (pendingSnapshot) {
      const toSave = pendingSnapshot;
      pendingSnapshot = null;
      options.onCommit(toSave);
    }
  }

  function cancelPending() {
    if (rafId !== null) {
      window.cancelAnimationFrame(rafId);
      rafId = null;
    }
    if (debounceTimer !== null) {
      window.clearTimeout(debounceTimer);
      debounceTimer = null;
    }
    pendingSnapshot = null;
  }

  /** 按恢复优先级：高亮 ID -> EPUB 锚点 ID -> 段落/字符锚点 -> anchorSnippet 段落文本 -> scrollRatio */
  function restorePosition(params: {
    highlightId?: string | null;
    anchorId?: string | null;
    anchorSnippet?: string;
    blockIndex?: number;
    charOffset?: number;
    scrollRatio: number;
  }) {
    const el = options.containerRef.value;
    if (!el) return;
    cancelPending();
    suppressUntil = performance.now() + 140;

    if (params.highlightId) {
      const marks = el.querySelectorAll<HTMLElement>("mark.reader-highlight[data-highlight-id]");
      for (let i = 0; i < marks.length; i += 1) {
        if (marks[i].dataset.highlightId === params.highlightId) {
          const offset =
            marks[i].getBoundingClientRect().top - el.getBoundingClientRect().top + el.scrollTop - 80;
          el.scrollTop = Math.max(0, offset);
          return;
        }
      }
    }

    if (params.anchorId) {
      const target = document.getElementById(params.anchorId);
      if (target && el.contains(target)) {
        const offset =
          target.getBoundingClientRect().top - el.getBoundingClientRect().top + el.scrollTop - 20;
        el.scrollTop = Math.max(0, offset);
        return;
      }
    }

    if (typeof params.blockIndex === "number" && params.blockIndex >= 0) {
      const blocks = el.querySelectorAll<HTMLElement>(BLOCK_SELECTOR);
      const block = blocks[params.blockIndex];
      if (block) {
        const offset =
          block.getBoundingClientRect().top - el.getBoundingClientRect().top + el.scrollTop - 20;
        el.scrollTop = Math.max(0, offset);
        return;
      }
    }

    const needle = normalizeSnippet(params.anchorSnippet ?? "");
    if (needle.length >= 2) {
      const shortNeedle = needle.slice(0, 18);
      const blocks = el.querySelectorAll<HTMLElement>(BLOCK_SELECTOR);
      for (let i = 0; i < blocks.length; i += 1) {
        const block = blocks[i];
        const text = (block.textContent ?? "").replace(/\s+/g, " ").trim();
        if (text.includes(needle) || (shortNeedle.length >= 6 && text.includes(shortNeedle))) {
          const offset =
            block.getBoundingClientRect().top - el.getBoundingClientRect().top + el.scrollTop - 20;
          el.scrollTop = Math.max(0, offset);
          return;
        }
      }
    }

    const maxScroll = Math.max(0, el.scrollHeight - el.clientHeight);
    const ratio = Number.isFinite(params.scrollRatio)
      ? Math.min(1, Math.max(0, params.scrollRatio))
      : 0;
    el.scrollTop = Math.round(maxScroll * ratio);
  }

  function attach(el: HTMLElement | null) {
    el?.addEventListener("scroll", handleScroll, { passive: true });
  }

  function detach(el: HTMLElement | null) {
    el?.removeEventListener("scroll", handleScroll);
  }

  onBeforeUnmount(() => {
    flush();
  });

  return {
    attach,
    detach,
    captureSnapshot,
    restorePosition,
    flush,
    cancelPending,
  };
}
