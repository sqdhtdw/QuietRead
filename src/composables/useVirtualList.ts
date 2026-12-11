import { computed, onBeforeUnmount, ref, watch, type Ref } from "vue";

export function useVirtualList<T>(
  items: Ref<T[]>,
  containerRef: Ref<HTMLElement | null>,
  itemHeight: number,
  overscan = 10,
) {
  const scrollTop = ref(0);
  const viewportHeight = ref(0);
  let boundEl: HTMLElement | null = null;
  let rafId: number | null = null;
  let resizeObserver: ResizeObserver | null = null;

  function cancelScrollRaf() {
    if (rafId !== null) {
      window.cancelAnimationFrame(rafId);
      rafId = null;
    }
  }

  function clampScrollTop(rawTop: number, height: number): number {
    const maxScroll = Math.max(0, items.value.length * itemHeight - height);
    return Math.min(Math.max(0, rawTop), maxScroll);
  }

  /** 同步读取滚动容器最新的 clientHeight 与 scrollTop */
  function syncViewport() {
    const el = containerRef.value;
    if (!el) return;
    cancelScrollRaf();
    const measured = el.clientHeight;
    if (measured > 0) {
      viewportHeight.value = measured;
    }
    const effectiveHeight = viewportHeight.value;
    const clamped = clampScrollTop(el.scrollTop, effectiveHeight);
    if (el.scrollTop !== clamped) {
      el.scrollTop = clamped;
    }
    scrollTop.value = clamped;
  }

  function onScroll() {
    if (rafId !== null) return;
    rafId = window.requestAnimationFrame(() => {
      rafId = null;
      const el = containerRef.value;
      if (!el) return;
      if (el.clientHeight > 0 && el.clientHeight !== viewportHeight.value) {
        viewportHeight.value = el.clientHeight;
      }
      scrollTop.value = el.scrollTop;
    });
  }

  function unbind() {
    cancelScrollRaf();
    if (boundEl) {
      boundEl.removeEventListener("scroll", onScroll);
      boundEl = null;
    }
    if (resizeObserver) {
      resizeObserver.disconnect();
      resizeObserver = null;
    }
  }

  function bind(el: HTMLElement) {
    if (boundEl === el) return;
    unbind();
    boundEl = el;
    el.addEventListener("scroll", onScroll, { passive: true });
    if (typeof ResizeObserver !== "undefined") {
      resizeObserver = new ResizeObserver(() => {
        syncViewport();
      });
      resizeObserver.observe(el);
    }
    syncViewport();
  }

  // 监听 ref 挂载/重建（适配抽屉 v-if 显隐与筛选为空后 DOM 重建）
  watch(
    containerRef,
    (el) => {
      if (el) {
        bind(el);
      } else {
        unbind();
      }
    },
    { flush: "post", immediate: true },
  );

  watch(
    () => items.value.length,
    () => {
      const el = containerRef.value;
      if (!el) {
        scrollTop.value = 0;
        return;
      }
      const clamped = clampScrollTop(el.scrollTop, viewportHeight.value);
      if (el.scrollTop !== clamped) {
        el.scrollTop = clamped;
      }
      scrollTop.value = clamped;
    },
    { flush: "post" },
  );

  const totalHeight = computed(() => items.value.length * itemHeight);

  const visibleRange = computed(() => {
    const total = items.value.length;
    if (total === 0) {
      return { start: 0, end: 0 };
    }
    const effectiveHeight = viewportHeight.value > 0 ? viewportHeight.value : itemHeight * 12;
    const start = Math.max(0, Math.floor(scrollTop.value / itemHeight) - overscan);
    const visibleCount = Math.ceil(effectiveHeight / itemHeight);
    const end = Math.min(total, start + visibleCount + overscan * 2);
    return { start, end };
  });

  const visibleItems = computed(() => {
    const { start, end } = visibleRange.value;
    const slice = items.value.slice(start, end);
    return slice.map((item, offset) => ({
      item,
      index: start + offset,
      top: (start + offset) * itemHeight,
    }));
  });

  function scrollToIndex(index: number) {
    const el = containerRef.value;
    if (!el || items.value.length === 0) return;
    cancelScrollRaf();
    if (el.clientHeight > 0) {
      viewportHeight.value = el.clientHeight;
    }
    const clampedIndex = Math.min(Math.max(0, index), items.value.length - 1);
    const rawTop = clampedIndex * itemHeight - viewportHeight.value * 0.35;
    const targetTop = clampScrollTop(rawTop, viewportHeight.value);
    el.scrollTop = targetTop;
    scrollTop.value = targetTop;
  }

  onBeforeUnmount(() => {
    unbind();
  });

  return {
    totalHeight,
    visibleItems,
    scrollToIndex,
    syncViewport,
  };
}
