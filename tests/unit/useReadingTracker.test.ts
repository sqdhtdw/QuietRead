import { createApp, defineComponent } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const heartbeatMock = vi.fn<(deltaSeconds: number, chaptersDelta: number) => Promise<void>>(
  async () => {},
);

vi.mock("@/api/reader", () => ({
  recordReadingHeartbeat: (deltaSeconds: number, chaptersDelta: number) =>
    heartbeatMock(deltaSeconds, chaptersDelta),
}));

import { useReadingTracker } from "@/composables/useReadingTracker";

function mountTracker(options: Parameters<typeof useReadingTracker>[0]) {
  let api!: ReturnType<typeof useReadingTracker>;
  const host = document.createElement("div");
  const app = createApp(
    defineComponent({
      setup() {
        api = useReadingTracker(options);
        return () => null;
      },
    }),
  );
  app.mount(host);
  return { api, unmount: () => app.unmount() };
}

function setVisibility(state: "visible" | "hidden") {
  Object.defineProperty(document, "visibilityState", {
    value: state,
    configurable: true,
  });
  document.dispatchEvent(new Event("visibilitychange"));
}

describe("useReadingTracker 防挂机阅读计时", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-12-11T12:00:00.000Z"));
    heartbeatMock.mockClear();
    heartbeatMock.mockResolvedValue(undefined);
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
    setVisibility("visible");
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("常规阅读每 30s 落盘，超过 60s 无交互自动停止累加，交互后恢复", async () => {
    const { api, unmount } = mountTracker({
      isActive: () => true,
      isTtsPlaying: () => false,
      isAutoReading: () => false,
    });

    api.recordChapterTurn();
    await vi.advanceTimersByTimeAsync(30_000);
    expect(heartbeatMock).toHaveBeenCalledTimes(1);
    expect(heartbeatMock).toHaveBeenLastCalledWith(30, 1);

    // 再过 30s 刚好触及 60s 活跃边界，应再上报 30s
    await vi.advanceTimersByTimeAsync(30_000);
    expect(heartbeatMock).toHaveBeenCalledTimes(2);
    expect(heartbeatMock).toHaveBeenLastCalledWith(30, 0);

    // 继续挂机 90s 无任何交互，不再累加与上报
    await vi.advanceTimersByTimeAsync(90_000);
    expect(heartbeatMock).toHaveBeenCalledTimes(2);

    // 触发滚轮交互后恢复计时
    window.dispatchEvent(new Event("wheel"));
    await vi.advanceTimersByTimeAsync(30_000);
    expect(heartbeatMock).toHaveBeenCalledTimes(3);
    expect(heartbeatMock).toHaveBeenLastCalledWith(30, 0);
    unmount();
  });

  it("自动阅读运行中（仅可见态）与 TTS 朗读中（含后台隐藏）免除 60s 键鼠交互限制", async () => {
    let autoReading = true;
    let ttsPlaying = false;

    const { unmount } = mountTracker({
      isActive: () => true,
      isTtsPlaying: () => ttsPlaying,
      isAutoReading: () => autoReading,
    });

    // 无任何键鼠交互持续 90s，自动阅读期间仍正常每 30s 上报（共 3 次）
    await vi.advanceTimersByTimeAsync(90_000);
    expect(heartbeatMock).toHaveBeenCalledTimes(3);

    // 切后台时自动阅读暂停计入
    setVisibility("hidden");
    await vi.advanceTimersByTimeAsync(60_000);
    expect(heartbeatMock).toHaveBeenCalledTimes(3);

    // 后台开启 TTS 朗读，即使无交互且不可见仍持续计入
    autoReading = false;
    ttsPlaying = true;
    await vi.advanceTimersByTimeAsync(30_000);
    expect(heartbeatMock).toHaveBeenCalledTimes(4);
    expect(heartbeatMock).toHaveBeenLastCalledWith(30, 0);
    unmount();
  });

  it("心跳失败时回填缓冲区并在下次刷盘补发", async () => {
    heartbeatMock.mockRejectedValueOnce(new Error("busy"));
    const { api, unmount } = mountTracker({
      isActive: () => true,
      isTtsPlaying: () => true,
      isAutoReading: () => false,
    });

    await vi.advanceTimersByTimeAsync(30_000);
    expect(heartbeatMock).toHaveBeenCalledTimes(1);
    expect(heartbeatMock).toHaveBeenLastCalledWith(30, 0);

    heartbeatMock.mockResolvedValueOnce(undefined);
    await vi.advanceTimersByTimeAsync(10_000);
    await api.flush();
    expect(heartbeatMock).toHaveBeenCalledTimes(2);
    expect(heartbeatMock).toHaveBeenLastCalledWith(40, 0);
    unmount();
  });
});
