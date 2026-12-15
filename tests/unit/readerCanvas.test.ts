import { createApp, defineComponent, nextTick, ref } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import ReaderCanvas, { type PageStatePayload } from "@/components/reader/ReaderCanvas.vue";
import type { ChapterContent, PageTurnMode, ReadingMode } from "@/types";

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

  function mountCanvas(mode: ReadingMode, turnMode?: PageTurnMode) {
    const readingMode = ref<ReadingMode>(mode);
    const pageTurnMode = ref<PageTurnMode | undefined>(turnMode);
    const hasPrev = ref(true);
    const hasNext = ref(true);
    const wheelPrev = vi.fn();
    const wheelNext = vi.fn();
    const centerClick = vi.fn();
    const pageChanges: PageStatePayload[] = [];
    const canvasRef = ref<InstanceType<typeof ReaderCanvas> | null>(null);

    const host = document.createElement("div");
    document.body.appendChild(host);
    const app = createApp(
      defineComponent({
        components: { ReaderCanvas },
        setup() {
          return {
            readingMode,
            pageTurnMode,
            hasPrev,
            hasNext,
            wheelPrev,
            wheelNext,
            centerClick,
            pageChanges,
            canvasRef,
          };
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
            :page-turn-mode="pageTurnMode"
            :content-width="600"
            :page-padding-x="20"
            layout-key="default"
            @wheel-prev-chapter="wheelPrev"
            @wheel-next-chapter="wheelNext"
            @center-click="centerClick"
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
      centerClick,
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

  it("左右仿真模式（curl）在 402×874 视口支持 30%/40%/30% 点击热区、跟手拖拽翻页与半途回弹", async () => {
    const rafQueue: FrameRequestCallback[] = [];
    vi.spyOn(window, "requestAnimationFrame").mockImplementation((cb) => {
      rafQueue.push(cb);
      return rafQueue.length;
    });
    vi.spyOn(window, "cancelAnimationFrame").mockImplementation(() => {
      rafQueue.length = 0;
    });
    const flushAnimation = () => {
      for (let i = 0; i < 10; i += 1) {
        perfNow += 60;
        const pending = rafQueue.splice(0);
        for (const cb of pending) cb(perfNow);
      }
    };

    const ctx = mountCanvas("paginated-single", "curl");
    // 模拟 iPhone 17 Pro 逻辑视口 402×874（扣除安全区后 wrap 402×778，sidePad=20 -> colWidth=362, gap=40, stride=402）
    defineBoxMetrics(ctx.wrap, { clientWidth: 402, clientHeight: 778 });
    vi.spyOn(ctx.wrap, "getBoundingClientRect").mockReturnValue({
      left: 0,
      top: 62,
      right: 402,
      bottom: 840,
      width: 402,
      height: 778,
      x: 0,
      y: 62,
      toJSON: () => ({}),
    });
    // 3 页总宽：362*3 + 40*2 = 1166
    defineBoxMetrics(ctx.scroll, { clientWidth: 362, clientHeight: 748, scrollWidth: 1166, scrollHeight: 748 });
    await ctx.canvasRef.value!.restorePaginatedPosition({ scrollRatio: 0 });
    expect(ctx.pageChanges[ctx.pageChanges.length - 1]).toMatchObject({ pageIndex: 0, totalPages: 3 });

    // 1. 点击中间 40%（x=201）-> 触发 centerClick，不翻页
    ctx.wrap.dispatchEvent(new MouseEvent("click", { clientX: 201, clientY: 400, bubbles: true }));
    expect(ctx.centerClick).toHaveBeenCalledTimes(1);
    expect(ctx.scroll.scrollLeft).toBe(0);

    // 2. 点击右侧 30%（x=360）-> 触发仿真动画翻至第 2 页（stride=402）
    ctx.wrap.dispatchEvent(new MouseEvent("click", { clientX: 360, clientY: 400, bubbles: true }));
    await nextTick();
    const overlay = ctx.host.querySelector<HTMLElement>(".page-turn-overlay")!;
    expect(overlay.style.display).not.toBe("none");
    flushAnimation();
    await nextTick();
    expect(ctx.scroll.scrollLeft).toBe(402);
    expect(ctx.pageChanges[ctx.pageChanges.length - 1].pageIndex).toBe(1);

    // 3. 窄屏（402 < 640）鼠标左键慢速拖拽 50px（< 25%）松手 -> 半途回弹保持第 2 页
    ctx.wrap.dispatchEvent(new MouseEvent("mousedown", { button: 0, clientX: 320, clientY: 420, bubbles: true }));
    perfNow += 40;
    window.dispatchEvent(new MouseEvent("mousemove", { clientX: 270, clientY: 421, bubbles: true }));
    perfNow += 320;
    window.dispatchEvent(new MouseEvent("mouseup", { clientX: 270, clientY: 421, bubbles: true }));
    flushAnimation();
    await nextTick();
    expect(ctx.scroll.scrollLeft).toBe(402);

    // 4. 点击左侧 30%（x=40）-> 回到第 1 页
    perfNow += 400;
    ctx.wrap.dispatchEvent(new MouseEvent("click", { clientX: 40, clientY: 400, bubbles: true }));
    flushAnimation();
    await nextTick();
    expect(ctx.scroll.scrollLeft).toBe(0);

    // 5. 首页点击左侧 30% -> 跨章返回上一章
    perfNow += 400;
    ctx.wrap.dispatchEvent(new MouseEvent("click", { clientX: 40, clientY: 400, bubbles: true }));
    flushAnimation();
    await nextTick();
    expect(ctx.wheelPrev).toHaveBeenCalledTimes(1);

    ctx.unmount();
  });

  it("桌面宽屏（>= 640px）禁用鼠标左键拖拽翻页以保留原生划词", async () => {
    const ctx = mountCanvas("paginated-single", "curl");
    defineBoxMetrics(ctx.wrap, { clientWidth: 1024, clientHeight: 720 });
    defineBoxMetrics(ctx.scroll, { clientWidth: 600, clientHeight: 644, scrollWidth: 1880, scrollHeight: 644 });
    await ctx.canvasRef.value!.restorePaginatedPosition({ scrollRatio: 0 });

    ctx.wrap.dispatchEvent(new MouseEvent("mousedown", { button: 0, clientX: 700, clientY: 360, bubbles: true }));
    perfNow += 30;
    window.dispatchEvent(new MouseEvent("mousemove", { clientX: 400, clientY: 360, bubbles: true }));
    await nextTick();
    const overlay = ctx.host.querySelector<HTMLElement>(".page-turn-overlay")!;
    // 未启动拖拽过渡层，左键完全留给原生划词
    expect(overlay.style.display).toBe("none");
    window.dispatchEvent(new MouseEvent("mouseup", { clientX: 400, clientY: 360, bubbles: true }));
    expect(ctx.scroll.scrollLeft).toBe(0);

    ctx.unmount();
  });
});
