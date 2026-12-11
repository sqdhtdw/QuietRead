import { createApp, defineComponent } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useAutoRead } from "@/composables/useAutoRead";

function mountComposable<T>(factory: () => T): { api: T; unmount: () => void } {
  let api!: T;
  const host = document.createElement("div");
  const app = createApp(
    defineComponent({
      setup() {
        api = factory();
        return () => null;
      },
    }),
  );
  app.mount(host);
  return { api, unmount: () => app.unmount() };
}

describe("useAutoRead 自动滚屏与定时翻页", () => {
  let rafQueue: Array<(ts: number) => void> = [];
  let nextRafId = 1;
  let nowMs = 0;

  beforeEach(() => {
    rafQueue = [];
    nextRafId = 1;
    nowMs = 1000;
    vi.spyOn(window, "requestAnimationFrame").mockImplementation((cb) => {
      rafQueue.push(cb);
      return nextRafId++;
    });
    vi.spyOn(window, "cancelAnimationFrame").mockImplementation(() => {
      rafQueue = [];
    });
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  function stepBy(dtMs: number) {
    nowMs += dtMs;
    const batch = rafQueue.splice(0, rafQueue.length);
    for (const cb of batch) {
      cb(nowMs);
    }
  }

  it("高刷屏 4ms / 8ms 小帧间隔下亚像素累加器稳定推进 scrollTop（模拟整数截断容器）", () => {
    let rawTop = 0;
    const container = document.createElement("div");
    Object.defineProperty(container, "scrollHeight", { value: 2000, configurable: true });
    Object.defineProperty(container, "clientHeight", { value: 600, configurable: true });
    Object.defineProperty(container, "scrollTop", {
      get: () => rawTop,
      set: (v: number) => {
        // 模拟真实 Chromium/WebView2 非缩放屏对 scrollTop 向下取整
        rawTop = Math.floor(v);
      },
      configurable: true,
    });

    const { api, unmount } = mountComposable(() =>
      useAutoRead({
        isPaginated: () => false,
        getScrollContainer: () => container,
        getScrollSpeed: () => 48, // 48 px/s -> 4ms=0.192px, 8ms=0.384px
        getFlipIntervalSec: () => 8,
        canRun: () => true,
        hasNextChapter: () => true,
        turnNextPage: () => "turned",
        isAtPaginatedEnd: () => false,
        advanceToNextChapter: async () => true,
        onReachBookEnd: vi.fn(),
      }),
    );

    api.start();
    // 首帧建立基准时间
    stepBy(0);
    // 连续 250 帧 * 4ms = 1000ms，理论推进正好 48px
    for (let i = 0; i < 250; i += 1) {
      stepBy(4);
    }
    expect(rawTop).toBe(48);

    // 再连续 125 帧 * 8ms = 1000ms，理论累计 96px
    for (let i = 0; i < 125; i += 1) {
      stepBy(8);
    }
    expect(rawTop).toBe(96);
    unmount();
  });

  it("滚屏触底停顿 1.2s 后自动切入下一章，末章末尾暂停并回调 onReachBookEnd", async () => {
    let hasNext = true;
    const container = document.createElement("div");
    Object.defineProperty(container, "scrollHeight", { value: 1000, configurable: true });
    Object.defineProperty(container, "clientHeight", { value: 600, configurable: true });
    let rawTop = 400;
    Object.defineProperty(container, "scrollTop", {
      get: () => rawTop,
      set: (v: number) => {
        rawTop = v;
      },
      configurable: true,
    });

    const advance = vi.fn(async () => {
      rawTop = 0;
      return true;
    });
    const onEnd = vi.fn();

    const { api, unmount } = mountComposable(() =>
      useAutoRead({
        isPaginated: () => false,
        getScrollContainer: () => container,
        getScrollSpeed: () => 60,
        getFlipIntervalSec: () => 5,
        canRun: () => true,
        hasNextChapter: () => hasNext,
        turnNextPage: () => "turned",
        isAtPaginatedEnd: () => false,
        advanceToNextChapter: advance,
        onReachBookEnd: onEnd,
      }),
    );

    api.start();
    stepBy(0);
    // 1100ms 尚未满 1200ms 停顿，不应提前切章
    for (let i = 0; i < 11; i += 1) {
      stepBy(100);
    }
    expect(api.waitingNextChapter.value).toBe(true);
    expect(advance).not.toHaveBeenCalled();

    stepBy(100);
    expect(advance).toHaveBeenCalledTimes(1);
    await Promise.resolve();
    await Promise.resolve();

    // 模拟到达最后一章末尾
    hasNext = false;
    rawTop = 400;
    stepBy(50);
    expect(api.paused.value).toBe(true);
    expect(onEnd).toHaveBeenCalledTimes(1);
    unmount();
  });

  it("翻页模式按设定秒数倒计时翻页、支持 resetFlipTimer 并在末页停顿 1.2s 后切章", async () => {
    let atEnd = false;
    const turnNextPage = vi.fn<"turned" | "chapter" | "end">(() => {
      atEnd = true;
      return "turned";
    });
    const advance = vi.fn(async () => {
      atEnd = false;
      return true;
    });

    const { api, unmount } = mountComposable(() =>
      useAutoRead({
        isPaginated: () => true,
        getScrollContainer: () => null,
        getScrollSpeed: () => 48,
        getFlipIntervalSec: () => 2,
        canRun: () => true,
        hasNextChapter: () => true,
        turnNextPage,
        isAtPaginatedEnd: () => atEnd,
        advanceToNextChapter: advance,
        onReachBookEnd: vi.fn(),
      }),
    );

    api.start();
    stepBy(0);
    for (let i = 0; i < 15; i += 1) {
      stepBy(100);
    }
    expect(api.flipRemainingSec.value).toBe(1);
    expect(turnNextPage).not.toHaveBeenCalled();

    // 手动重置后重新计时 2s
    api.resetFlipTimer();
    expect(api.flipRemainingSec.value).toBe(2);
    for (let i = 0; i < 20; i += 1) {
      stepBy(100);
    }
    expect(turnNextPage).toHaveBeenCalledTimes(1);

    // 到达末页后经过 2s 间隔进入 1.2s 章末停顿，随后切章
    for (let i = 0; i < 20; i += 1) {
      stepBy(100);
    }
    expect(api.waitingNextChapter.value).toBe(true);
    expect(advance).not.toHaveBeenCalled();

    for (let i = 0; i < 12; i += 1) {
      stepBy(100);
    }
    expect(advance).toHaveBeenCalledTimes(1);
    await Promise.resolve();
    unmount();
  });
});
