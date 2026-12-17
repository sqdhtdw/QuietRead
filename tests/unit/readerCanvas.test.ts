import { createApp, defineComponent, nextTick, ref } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import ReaderCanvas, { type PageStatePayload } from "@/components/reader/ReaderCanvas.vue";
import { syncThemeMetaColor, THEME_META_COLORS } from "@/stores/settings";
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
    const chapter = ref<ChapterContent>(SAMPLE_CHAPTER);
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
            chapter,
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
      hasPrev,
      hasNext,
      chapter,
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

  it("三层折痕卷页在 402×874 视口满足纯 translate3d 几何、无提前淡出、镜像分离与持久化缓存复用", async () => {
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
    // 4 页总宽：362*4 + 40*3 = 1568（stride = 402）
    defineBoxMetrics(ctx.scroll, { clientWidth: 362, clientHeight: 748, scrollWidth: 1568, scrollHeight: 748 });
    await ctx.canvasRef.value!.restorePaginatedPosition({ scrollRatio: 0 });
    // 执行空闲预热帧构建持久化缓存
    flushAnimation();

    const article = ctx.host.querySelector<HTMLElement>("article.reader-article")!;
    article.id = "source-article-id";
    const cloneSpy = vi.spyOn(article, "cloneNode");

    // 1. 拖动至 p ≈ 0.85（dx = -342 -> c = 402 - 342 = 60）：验证三层折痕几何与无提前淡出
    ctx.wrap.dispatchEvent(new MouseEvent("mousedown", { button: 0, clientX: 380, clientY: 400, bubbles: true }));
    perfNow += 16;
    window.dispatchEvent(new MouseEvent("mousemove", { clientX: 38, clientY: 400, bubbles: true }));
    // 模拟浏览器异步派发底层 scroll 事件，验证底层保持在目标下一页（402）而不会被重置回当前页（0）
    ctx.scroll.dispatchEvent(new Event("scroll"));
    await nextTick();
    expect(ctx.scroll.scrollLeft).toBe(402);

    const frontClip = ctx.host.querySelector<HTMLElement>(".page-front-clip")!;
    const frontCounter = ctx.host.querySelector<HTMLElement>(".page-front-counter")!;
    const underlayShadow = ctx.host.querySelector<HTMLElement>(".page-underlay-shadow")!;
    const flapA = ctx.host.querySelector<HTMLElement>(".page-curl-flap-a")!;
    const flapFreeShadow = ctx.host.querySelector<HTMLElement>(".page-curl-free-shadow")!;
    const flapB = ctx.host.querySelector<HTMLElement>(".page-curl-flap-b")!;
    const backMirror = ctx.host.querySelector<HTMLElement>(".page-curl-back-mirror")!;
    const flapCreaseShade = ctx.host.querySelector<HTMLElement>(".page-curl-crease-shade")!;
    const frontCloneArticle = ctx.host.querySelector<HTMLElement>(".page-front-counter article.reader-article")!;
    const backCloneArticle = ctx.host.querySelector<HTMLElement>(".page-curl-back-mirror article.reader-article")!;

    // 确认已彻底移除 rotateY 与 >0.78 提前淡出，严格使用纯 translate3d
    expect(frontClip.style.transform).toBe("translate3d(-342px, 0, 0)");
    expect(frontClip.style.opacity).toBe("1");
    expect(frontClip.style.transform).not.toContain("rotateY");
    expect(frontCounter.style.transform).toBe("translate3d(342px, 0, 0)");
    expect(underlayShadow.style.transform).toBe("translate3d(60px, 0, 0)");
    expect(Number(underlayShadow.style.opacity)).toBeGreaterThan(0.5);

    expect(flapA.style.transform).toBe("translate3d(-342px, 0, 0)");
    expect(flapA.style.opacity).toBe("1");
    expect(flapB.style.transform).toBe("translate3d(60px, 0, 0)");
    expect(flapFreeShadow.style.transform).toBe("translate3d(36px, 0, 0)");
    expect(flapCreaseShade.style.transform).toBe("translate3d(-60px, 0, 0)");

    // 确认镜像翻转壳与内层 article 页码偏移完全分离，且克隆属性已清理
    expect(backMirror.style.transform).toBe("translate3d(402px, 0, 0) scaleX(-1)");
    expect(backCloneArticle.style.transform).toBe("translate3d(-0px, 0, 0)");
    expect(backCloneArticle.style.transform).not.toContain("scaleX");
    expect(frontCloneArticle.getAttribute("id")).toBeNull();
    expect(backCloneArticle.getAttribute("id")).toBeNull();
    expect(frontCloneArticle.getAttribute("aria-hidden")).toBe("true");
    expect(backCloneArticle.getAttribute("aria-hidden")).toBe("true");
    expect(frontCloneArticle.style.pointerEvents).toBe("none");
    expect(backCloneArticle.style.pointerEvents).toBe("none");

    // 松手完成翻至第 2 页
    perfNow += 20;
    window.dispatchEvent(new MouseEvent("mouseup", { clientX: 38, clientY: 400, bubbles: true }));
    flushAnimation();
    await nextTick();
    expect(ctx.scroll.scrollLeft).toBe(402);

    // 2. 缓存复用校验：再连续快点翻 2 页（第 2 页 -> 第 3 页 -> 第 4 页），全程 0 次额外 cloneNode
    const cloneCallsBeforeFastClicks = cloneSpy.mock.calls.length;
    perfNow += 400;
    ctx.wrap.dispatchEvent(new MouseEvent("click", { clientX: 360, clientY: 400, bubbles: true }));
    perfNow += 60;
    const pending1 = rafQueue.splice(0);
    for (const cb of pending1) cb(perfNow);
    // 动画中途直接再次点击右侧热区打断并连翻
    ctx.wrap.dispatchEvent(new MouseEvent("click", { clientX: 360, clientY: 400, bubbles: true }));
    flushAnimation();
    await nextTick();
    expect(ctx.scroll.scrollLeft).toBe(1206); // 第 4 页（index 3）
    expect(cloneSpy.mock.calls.length).toBe(cloneCallsBeforeFastClicks);
    // 静止态清空主容器 transform，绝不残留 translate3d(0, 0, 0)
    expect(ctx.scroll.style.transform).toBe("");

    ctx.unmount();
  });

  it("全书首末章边界施加非线性橡皮筋阻力不进入空白层，左边缘 18px 保护拖动且回翻跨章无闪头", async () => {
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
    ctx.hasPrev.value = false;
    ctx.hasNext.value = false;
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
    // 2 页总宽：362*2 + 40 = 764
    defineBoxMetrics(ctx.scroll, { clientWidth: 362, clientHeight: 748, scrollWidth: 764, scrollHeight: 748 });
    await ctx.canvasRef.value!.restorePaginatedPosition({ scrollRatio: 0 });

    const overlay = ctx.host.querySelector<HTMLElement>(".page-turn-overlay")!;

    // 1. 屏幕左边缘 12px 内向右拖动 -> 被左边缘保护忽略，不触发橡皮筋也不开覆盖层
    ctx.wrap.dispatchEvent(new MouseEvent("mousedown", { button: 0, clientX: 12, clientY: 400, bubbles: true }));
    perfNow += 20;
    window.dispatchEvent(new MouseEvent("mousemove", { clientX: 150, clientY: 400, bubbles: true }));
    await nextTick();
    expect(overlay.style.display).toBe("none");
    expect(ctx.scroll.style.transform).toBe("");
    window.dispatchEvent(new MouseEvent("mouseup", { clientX: 150, clientY: 400, bubbles: true }));

    // 2. 全书首页（x=60 向右拖 160px）-> 施加非线性橡皮筋阻力，不进入空白翻页层，松手回弹后清空 transform
    ctx.wrap.dispatchEvent(new MouseEvent("mousedown", { button: 0, clientX: 60, clientY: 400, bubbles: true }));
    perfNow += 20;
    window.dispatchEvent(new MouseEvent("mousemove", { clientX: 220, clientY: 400, bubbles: true }));
    await nextTick();
    expect(overlay.style.display).toBe("none");
    expect(ctx.scroll.classList.contains("is-rubberband-active")).toBe(true);
    expect(ctx.scroll.style.transform).toMatch(/^translate3d\(\d+px, 0, 0\)$/);
    perfNow += 20;
    window.dispatchEvent(new MouseEvent("mouseup", { clientX: 220, clientY: 400, bubbles: true }));
    flushAnimation();
    await nextTick();
    expect(ctx.scroll.style.transform).toBe("");
    expect(ctx.scroll.classList.contains("is-rubberband-active")).toBe(false);

    // 3. 启用上一章后，在首页点击左侧最边缘（x=12）仍触发上一页热区并跨章回翻，且底层保持隐藏直到末页对齐
    ctx.hasPrev.value = true;
    await nextTick();
    perfNow += 400;
    ctx.wrap.dispatchEvent(new MouseEvent("click", { clientX: 12, clientY: 400, bubbles: true }));
    flushAnimation();
    await nextTick();
    expect(ctx.wheelPrev).toHaveBeenCalledTimes(1);
    // 提交跨章后底层立刻被同主题纸面遮挡，防止新章先闪现第 1 页（闪头）
    expect(ctx.scroll.classList.contains("is-underlay-hidden")).toBe(true);

    // 模拟上一章加载后执行 alignEnd 恢复 -> 滚动对齐至末页（402）后再显影
    await ctx.canvasRef.value!.restorePaginatedPosition({ scrollRatio: 1, alignEnd: true });
    await nextTick();
    expect(ctx.scroll.scrollLeft).toBe(402);
    expect(ctx.scroll.classList.contains("is-underlay-hidden")).toBe(false);

    ctx.unmount();
  });

  it("scroll 模式触控边缘切章：同一次滑到底不误切，停稳后二次上拉/下拉切章、兼容短章并防首末章误触发", async () => {
    function makeTouchEvent(
      type: "touchstart" | "touchmove" | "touchend" | "touchcancel",
      x: number,
      y: number,
    ): Event {
      const ev = new Event(type, { bubbles: true, cancelable: true });
      const point = { clientX: x, clientY: y };
      Object.defineProperty(ev, "touches", {
        value: type === "touchend" || type === "touchcancel" ? [] : [point],
        configurable: true,
      });
      Object.defineProperty(ev, "changedTouches", { value: [point], configurable: true });
      return ev;
    }

    const ctx = mountCanvas("scroll", "scroll");
    defineBoxMetrics(ctx.scroll, { clientWidth: 402, clientHeight: 778, scrollHeight: 1600 });

    // 1. 起手位于正文中部（未触底）一路滑到底部 -> 同一次拖拽严禁触发切章或弹出提示
    ctx.scroll.scrollTop = 300;
    ctx.wrap.dispatchEvent(makeTouchEvent("touchstart", 200, 600));
    ctx.scroll.scrollTop = 822; // 滑到底部（1600 - 778 = 822）
    ctx.wrap.dispatchEvent(makeTouchEvent("touchmove", 200, 460));
    await nextTick();
    expect(ctx.host.querySelector(".edge-switch-hint")).toBeNull();
    ctx.wrap.dispatchEvent(makeTouchEvent("touchend", 200, 460));
    expect(ctx.wheelNext).not.toHaveBeenCalled();

    // 2. 已在底部停稳（容差 <= 2px，测试 820.5 模拟 @3x 小数像素）-> 再次上拉触发提示并切下一章
    ctx.scroll.scrollTop = 820.5;
    ctx.wrap.dispatchEvent(makeTouchEvent("touchstart", 200, 620));
    ctx.wrap.dispatchEvent(makeTouchEvent("touchmove", 200, 585)); // pull=35px -> 继续上拉提示
    await nextTick();
    expect(ctx.host.querySelector(".edge-switch-hint")?.textContent).toContain("继续上拉进入下一章");
    ctx.wrap.dispatchEvent(makeTouchEvent("touchmove", 200, 530)); // pull=90px >= 68 -> 松手进入下一章
    await nextTick();
    expect(ctx.host.querySelector(".edge-switch-hint")?.textContent).toContain("松手进入下一章");
    const article = ctx.host.querySelector<HTMLElement>("article.reader-article")!;
    expect(article.style.transform).toMatch(/^translate3d\(0(?:px)?, -\d+px, 0(?:px)?\)$/);
    ctx.wrap.dispatchEvent(makeTouchEvent("touchend", 200, 530));
    await nextTick();
    expect(ctx.wheelNext).toHaveBeenCalledTimes(1);
    expect(article.style.transform).toBe("");

    // 3. 顶部停稳（scrollTop = 1.5 <= 2）-> 下拉触发切回上一章并先遮挡底层防闪章首，revealScrollUnderlay 后显影
    ctx.scroll.scrollTop = 1.5;
    ctx.wrap.dispatchEvent(makeTouchEvent("touchstart", 200, 260));
    ctx.wrap.dispatchEvent(makeTouchEvent("touchmove", 200, 350)); // pull=90px
    await nextTick();
    expect(ctx.host.querySelector(".edge-switch-hint")?.textContent).toContain("松手返回上一章");
    ctx.wrap.dispatchEvent(makeTouchEvent("touchend", 200, 350));
    await nextTick();
    expect(ctx.wheelPrev).toHaveBeenCalledTimes(1);
    expect(ctx.scroll.classList.contains("is-underlay-hidden")).toBe(true);
    ctx.canvasRef.value!.revealScrollUnderlay();
    await nextTick();
    expect(ctx.scroll.classList.contains("is-underlay-hidden")).toBe(false);

    // 4. 短章节（scrollHeight <= clientHeight + 2）同时满足触顶/触底 -> 上拉下一章、下拉上一章互不干扰
    defineBoxMetrics(ctx.scroll, { clientWidth: 402, clientHeight: 778, scrollHeight: 500 });
    ctx.scroll.scrollTop = 0;
    ctx.wrap.dispatchEvent(makeTouchEvent("touchstart", 200, 500));
    ctx.wrap.dispatchEvent(makeTouchEvent("touchmove", 200, 410));
    ctx.wrap.dispatchEvent(makeTouchEvent("touchend", 200, 410));
    expect(ctx.wheelNext).toHaveBeenCalledTimes(2);

    ctx.wrap.dispatchEvent(makeTouchEvent("touchstart", 200, 300));
    ctx.wrap.dispatchEvent(makeTouchEvent("touchmove", 200, 390));
    ctx.wrap.dispatchEvent(makeTouchEvent("touchend", 200, 390));
    expect(ctx.wheelPrev).toHaveBeenCalledTimes(2);
    ctx.canvasRef.value!.revealScrollUnderlay();

    // 5. 全书末章时仅提示「已是最后一章」且松手不切章
    ctx.hasNext.value = false;
    await nextTick();
    ctx.wrap.dispatchEvent(makeTouchEvent("touchstart", 200, 500));
    ctx.wrap.dispatchEvent(makeTouchEvent("touchmove", 200, 410));
    await nextTick();
    expect(ctx.host.querySelector(".edge-switch-hint")?.textContent).toContain("已是最后一章");
    ctx.wrap.dispatchEvent(makeTouchEvent("touchend", 200, 410));
    expect(ctx.wheelNext).toHaveBeenCalledTimes(2);
    expect(article.style.transform).toBe("");

    ctx.unmount();
  });

  it("折叠章末连续空段落不误伤纯插图尾页，注脚点击放行且 theme-color 随四套主题同步", async () => {
    const ctx = mountCanvas("paginated-single", "curl");
    // 1. TXT 尾部连续空段落被折叠
    ctx.chapter.value = {
      ...SAMPLE_CHAPTER,
      paragraphs: ["有效首段。", "有效末段。", "", "   ", "\u3000"],
    };
    await nextTick();
    expect(ctx.host.querySelectorAll(".txt-paragraph").length).toBe(2);

    // 2. EPUB 章末连续空段落被标记隐藏，但包含 img 的尾段绝不被误隐藏
    ctx.chapter.value = {
      bookId: "0123456789abcdef01234567",
      format: "epub",
      chapterIndex: 0,
      title: "插图章",
      totalChapters: 2,
      charCount: 40,
      paragraphs: null,
      html: '<p>正文段落<sup role="doc-noteref">1</sup></p><p><img src="data:image/gif;base64,R0lGODlhAQABAAD/ACwAAAAAAQABAAACADs=" alt="插图" /></p><p><br/></p><p>&nbsp;</p>',
      anchorId: null,
    };
    await nextTick();
    const epubPs = ctx.host.querySelectorAll<HTMLElement>(".epub-body p");
    expect(epubPs.length).toBe(4);
    expect(epubPs[0].hasAttribute("data-qr-trailing-empty")).toBe(false);
    expect(epubPs[1].hasAttribute("data-qr-trailing-empty")).toBe(false); // 含 img，必须保留！
    expect(epubPs[2].getAttribute("data-qr-trailing-empty")).toBe("true");
    expect(epubPs[3].getAttribute("data-qr-trailing-empty")).toBe("true");

    // 3. 点击注脚元素优先放行，不触发中央菜单或翻页
    const noteRef = ctx.host.querySelector<HTMLElement>('[role="doc-noteref"]')!;
    noteRef.dispatchEvent(new MouseEvent("click", { clientX: 201, clientY: 400, bubbles: true }));
    expect(ctx.centerClick).not.toHaveBeenCalled();

    // 4. 四套主题 syncThemeMetaColor 同步 <meta name="theme-color"> 与 colorScheme
    syncThemeMetaColor("ink", true);
    const meta = document.querySelector<HTMLMetaElement>('meta[name="theme-color"]')!;
    expect(meta.content).toBe(THEME_META_COLORS.ink.reader);
    expect(document.documentElement.style.colorScheme).toBe("dark");
    syncThemeMetaColor("sepia", true);
    expect(meta.content).toBe(THEME_META_COLORS.sepia.reader);
    expect(document.documentElement.style.colorScheme).toBe("light");

    ctx.unmount();
  });
});
