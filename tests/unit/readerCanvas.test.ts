import { createApp, defineComponent, nextTick, ref } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import ReaderCanvas, { type PageStatePayload } from "@/components/reader/ReaderCanvas.vue";
import type { ChapterContent, ReadingMode } from "@/types";

class MockResizeObserver {
  observe = vi.fn();
  unobserve = vi.fn();
  disconnect = vi.fn();
}

const SAMPLE_CHAPTER: ChapterContent = {
  bookId: "0123456789abcdef01234567",
  format: "txt",
  chapterIndex: 1,
  title: "第二章 归途",
  totalChapters: 3,
  charCount: 120,
  paragraphs: ["段落一：微风拂过青石板路。", "段落二：檐角风铃轻响。"],
  html: null,
  anchorId: null,
};

function defineBoxMetrics(
  el: HTMLElement,
  metrics: { clientWidth?: number; clientHeight?: number; scrollWidth?: number; scrollHeight?: number },
) {
  if (metrics.clientWidth !== undefined) {
    Object.defineProperty(el, "clientWidth", { value: metrics.clientWidth, configurable: true });
  }
  if (metrics.clientHeight !== undefined) {
    Object.defineProperty(el, "clientHeight", { value: metrics.clientHeight, configurable: true });
  }
  if (metrics.scrollWidth !== undefined) {
    Object.defineProperty(el, "scrollWidth", { value: metrics.scrollWidth, configurable: true });
  }
  if (metrics.scrollHeight !== undefined) {
    Object.defineProperty(el, "scrollHeight", { value: metrics.scrollHeight, configurable: true });
  }
}

describe("ReaderCanvas 翻页换算与滚轮防误触状态机", () => {
  let perfNow = 1000;

  beforeEach(() => {
    vi.useFakeTimers();
    perfNow = 1000;
    vi.spyOn(performance, "now").mockImplementation(() => perfNow);
    vi.stubGlobal("ResizeObserver", MockResizeObserver);
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  function mountCanvas(mode: ReadingMode) {
    const readingMode = ref<ReadingMode>(mode);
    const hasPrev = ref(true);
    const hasNext = ref(true);
    const wheelPrev = vi.fn();
    const wheelNext = vi.fn();
    const pageChanges: PageStatePayload[] = [];
    const canvasRef = ref<InstanceType<typeof ReaderCanvas> | null>(null);

    const host = document.createElement("div");
    document.body.appendChild(host);
    const app = createApp(
      defineComponent({
        components: { ReaderCanvas },
        setup() {
          return { readingMode, hasPrev, hasNext, wheelPrev, wheelNext, pageChanges, canvasRef };
        },
        template: `
          <ReaderCanvas
            ref="canvasRef"
            :chapter="chapter"
            :chapter-render-seq="1"
            :highlights="[]"
            :loading="false"
            :error="null"
            :has-prev="hasPrev"
            :has-next="hasNext"
            :reading-mode="readingMode"
            :content-width="600"
            :page-padding-x="40"
            layout-key="default"
            @wheel-prev-chapter="wheelPrev"
            @wheel-next-chapter="wheelNext"
            @page-change="(p) => pageChanges.push(p)"
          />
        `,
        data: () => ({ chapter: SAMPLE_CHAPTER }),
      }),
    );
    app.mount(host);
    const wrap = host.querySelector<HTMLElement>(".reader-canvas-wrap")!;
    const scroll = host.querySelector<HTMLElement>(".reader-scroll")!;
    return {
      host,
      wrap,
      scroll,
      canvasRef,
      hasNext,
      wheelPrev,
      wheelNext,
      pageChanges,
      unmount: () => {
        app.unmount();
        host.remove();
      },
    };
  }

  it("翻页模式下页码与 scrollRatio 精确双向换算并对齐整数页 scrollLeft", async () => {
    const ctx = mountCanvas("paginated-single");
    // wrap 宽 800 -> colWidth=600, colGap=40, pageStride=640；3 页 scrollWidth = 600*3 + 40*2 = 1880
    defineBoxMetrics(ctx.wrap, { clientWidth: 800, clientHeight: 676 });
    defineBoxMetrics(ctx.scroll, { clientWidth: 600, clientHeight: 600, scrollWidth: 1880, scrollHeight: 600 });

    const snapMid = await ctx.canvasRef.value!.restorePaginatedPosition({ scrollRatio: 0.5 });
    expect(snapMid.scrollRatio).toBeCloseTo(0.5, 5);
    expect(ctx.scroll.scrollLeft).toBe(640);
    expect(ctx.pageChanges[ctx.pageChanges.length - 1]).toMatchObject({
      pageIndex: 1,
      totalPages: 3,
      effectiveColumns: 1,
    });

    // 向后翻至末页 -> scrollRatio = 1, scrollLeft = 1280
    expect(ctx.canvasRef.value!.turnPageBy(1, true)).toBe("turned");
    expect(ctx.scroll.scrollLeft).toBe(1280);
    expect(ctx.pageChanges[ctx.pageChanges.length - 1].scrollRatio).toBe(1);

    // 末页继续向后翻 -> 跨章事件
    expect(ctx.canvasRef.value!.turnPageBy(1, true)).toBe("chapter");
    expect(ctx.wheelNext).toHaveBeenCalledTimes(1);

    // 单页章节 scrollRatio 恒为 0
    defineBoxMetrics(ctx.scroll, { clientWidth: 600, clientHeight: 600, scrollWidth: 600, scrollHeight: 600 });
    const snapSingle = await ctx.canvasRef.value!.restorePaginatedPosition({ scrollRatio: 1 });
    expect(snapSingle.scrollRatio).toBe(0);
    expect(ctx.scroll.scrollLeft).toBe(0);

    ctx.unmount();
  });

  it("滚动模式滚轮触底遵循 260ms 惯性锁、二次确认、1000ms 复位与 500ms 切章冷却", async () => {
    const ctx = mountCanvas("scroll");
    defineBoxMetrics(ctx.scroll, { clientWidth: 800, clientHeight: 600, scrollHeight: 1000 });

    // 模拟真实位移滚到底部（400）
    ctx.scroll.scrollTop = 400;
    ctx.scroll.dispatchEvent(new Event("scroll"));

    // 100ms（< 260ms 惯性锁）内连续下滚，不应显示提示也不应切章
    perfNow += 100;
    ctx.wrap.dispatchEvent(new WheelEvent("wheel", { deltaY: 100, bubbles: true }));
    ctx.wrap.dispatchEvent(new WheelEvent("wheel", { deltaY: 100, bubbles: true }));
    await nextTick();
    const expectHintHidden = () => {
      const el = ctx.host.querySelector(".edge-switch-hint");
      expect(el === null || el.classList.contains("edge-hint-leave-active")).toBe(true);
    };
    expectHintHidden();
    expect(ctx.wheelNext).not.toHaveBeenCalled();

    // 超过 260ms 后第 1 格显示边缘提示，尚未切换
    perfNow += 200; // 共 300ms
    ctx.wrap.dispatchEvent(new WheelEvent("wheel", { deltaY: 100, bubbles: true }));
    await nextTick();
    expect(ctx.host.querySelector(".edge-switch-hint")?.textContent).toContain("下一章");
    expect(ctx.wheelNext).not.toHaveBeenCalled();

    // 超过 1000ms 无继续滚动，自动清空蓄力并隐藏提示
    vi.advanceTimersByTime(1000);
    perfNow += 1000;
    await nextTick();
    expectHintHidden();

    // 重新第 1 格提示 + 第 2 格触发切章
    ctx.wrap.dispatchEvent(new WheelEvent("wheel", { deltaY: 100, bubbles: true }));
    perfNow += 50;
    ctx.wrap.dispatchEvent(new WheelEvent("wheel", { deltaY: 100, bubbles: true }));
    expect(ctx.wheelNext).toHaveBeenCalledTimes(1);

    // 500ms 冷却期内连续下滚被忽略
    perfNow += 200;
    ctx.wrap.dispatchEvent(new WheelEvent("wheel", { deltaY: 100, bubbles: true }));
    perfNow += 50;
    ctx.wrap.dispatchEvent(new WheelEvent("wheel", { deltaY: 100, bubbles: true }));
    expect(ctx.wheelNext).toHaveBeenCalledTimes(1);

    // 冷却期过后验证触控板小步进（累计 40 提示，累计 220 触发）
    perfNow += 300; // 距触发已 550ms
    ctx.wrap.dispatchEvent(new WheelEvent("wheel", { deltaY: 30, bubbles: true }));
    await nextTick();
    expectHintHidden();

    ctx.wrap.dispatchEvent(new WheelEvent("wheel", { deltaY: 15, bubbles: true })); // 累计 45
    await nextTick();
    expect(ctx.host.querySelector(".edge-switch-hint")).not.toBeNull();

    for (let i = 0; i < 6; i += 1) {
      ctx.wrap.dispatchEvent(new WheelEvent("wheel", { deltaY: 30, bubbles: true })); // 45 + 180 = 225
    }
    expect(ctx.wheelNext).toHaveBeenCalledTimes(2);
    ctx.unmount();
  });
});
