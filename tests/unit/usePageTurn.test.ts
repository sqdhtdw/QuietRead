import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  canUseMouseDrag,
  classifyTapZone,
  computeAnimationDurationMs,
  computeDragProgress,
  cubicBezierOut,
  evaluateGestureLock,
  GESTURE_DEADZONE_PX,
  MAX_TURN_DURATION_MS,
  MIN_TURN_DURATION_MS,
  shouldCommitPageTurn,
  usePageTurn,
  type TurnBoundaryKind,
  type TurnDirection,
  type TurnFrameInfo,
} from "@/composables/usePageTurn";

describe("usePageTurn 翻页手势判定与 120Hz 动画状态机", () => {
  let perfNow = 1000;
  let rafQueue: FrameRequestCallback[] = [];

  beforeEach(() => {
    perfNow = 1000;
    rafQueue = [];
    vi.spyOn(performance, "now").mockImplementation(() => perfNow);
    vi.spyOn(window, "requestAnimationFrame").mockImplementation((cb) => {
      rafQueue.push(cb);
      return rafQueue.length;
    });
    vi.spyOn(window, "cancelAnimationFrame").mockImplementation(() => {
      rafQueue = [];
    });
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  function flushFrames(stepMs: number, count: number) {
    for (let i = 0; i < count; i += 1) {
      perfNow += stepMs;
      const pending = rafQueue.splice(0);
      for (const cb of pending) {
        cb(perfNow);
      }
    }
  }

  it("精确区分三段式点击热区（30% / 40% / 30%）与桌面宽屏鼠标保护边界", () => {
    expect(classifyTapZone(0.05)).toBe("prev");
    expect(classifyTapZone(0.29)).toBe("prev");
    expect(classifyTapZone(0.3)).toBe("center");
    expect(classifyTapZone(0.5)).toBe("center");
    expect(classifyTapZone(0.7)).toBe("center");
    expect(classifyTapZone(0.71)).toBe("next");
    expect(classifyTapZone(0.95)).toBe("next");

    // 仅 < 640px 窄屏允许鼠标拖拽预览，桌面宽屏保留原生左键拖选划词
    expect(canUseMouseDrag(402)).toBe(true);
    expect(canUseMouseDrag(639)).toBe(true);
    expect(canUseMouseDrag(640)).toBe(false);
    expect(canUseMouseDrag(1280)).toBe(false);
  });

  it("遵循 10px 死区与横向主导锁定，动画时长恒在 280ms ~ 320ms 且曲线单调递增", () => {
    expect(GESTURE_DEADZONE_PX).toBeGreaterThanOrEqual(8);
    expect(GESTURE_DEADZONE_PX).toBeLessThanOrEqual(10);
    expect(evaluateGestureLock(6, 2)).toBe("pending");
    expect(evaluateGestureLock(-9, 3)).toBe("pending");
    expect(evaluateGestureLock(-12, 4)).toBe("horizontal");
    expect(evaluateGestureLock(4, 15)).toBe("vertical");

    expect(cubicBezierOut(0)).toBe(0);
    expect(cubicBezierOut(1)).toBe(1);
    expect(cubicBezierOut(0.5)).toBeGreaterThan(0.7);
    expect(cubicBezierOut(0.8)).toBeGreaterThan(cubicBezierOut(0.5));

    const dShort = computeAnimationDurationMs(0.7, 1);
    const dFull = computeAnimationDurationMs(0, 1);
    expect(dShort).toBeGreaterThanOrEqual(MIN_TURN_DURATION_MS);
    expect(dShort).toBeLessThanOrEqual(MAX_TURN_DURATION_MS);
    expect(dFull).toBe(MAX_TURN_DURATION_MS);
  });

  it("按 25% 位移或快速轻扫判定提交翻页，边界阻尼禁止提交", () => {
    expect(shouldCommitPageTurn(0.25, 0, 100, "page")).toBe(true);
    expect(shouldCommitPageTurn(0.24, 0.1, 90, "page")).toBe(false);
    expect(shouldCommitPageTurn(0.1, 0.6, 24, "page")).toBe(true);
    expect(shouldCommitPageTurn(0.5, 1.2, 200, "blocked")).toBe(false);
    expect(shouldCommitPageTurn(0.3, 0.1, 120, "chapter")).toBe(true);

    expect(computeDragProgress(200, 400, "page")).toBeCloseTo(0.5, 4);
    expect(computeDragProgress(200, 400, "blocked")).toBeLessThanOrEqual(0.22);
    expect(computeDragProgress(400, 400, "chapter")).toBeLessThanOrEqual(0.85);
  });

  it("跟手拖拽未达 25% 时平滑回弹恢复，超过 25% 时补完翻页并提交", () => {
    const frames: TurnFrameInfo[] = [];
    const onCommit = vi.fn();
    const onCancel = vi.fn();
    const onSettle = vi.fn();
    let boundary: TurnBoundaryKind = "page";

    const turn = usePageTurn({
      isEnabled: () => true,
      getTurnStyle: () => "curl",
      getViewportWidth: () => 402,
      resolveBoundary: () => boundary,
      onBeginTurn: () => true,
      onFrame: (info) => frames.push({ ...info }),
      onCommitTurn: onCommit,
      onCancelTurn: onCancel,
      onSettleEnd: onSettle,
    });

    // 1. 慢速拖动 60px（约 14.9% < 25%）松手 -> 平滑回弹取消
    turn.beginPointer(320, 400, "touch");
    perfNow += 50;
    expect(turn.movePointer(315, 400, "touch")).toBe(false); // 5px 在死区内
    perfNow += 150;
    expect(turn.movePointer(260, 402, "touch")).toBe(true); // -60px 突破死区锁定横向
    expect(turn.phase.value).toBe("dragging");
    expect(frames[frames.length - 1].progress).toBeCloseTo(60 / 402, 3);

    perfNow += 300; // 慢速停顿后再松手
    turn.endPointer(260, "touch");
    expect(turn.phase.value).toBe("animating");
    flushFrames(60, 8);
    expect(turn.phase.value).toBe("idle");
    expect(onCancel).toHaveBeenCalledTimes(1);
    expect(onCommit).not.toHaveBeenCalled();
    expect(frames[frames.length - 1].progress).toBeCloseTo(0, 4);

    // 2. 拖动 130px（约 32.3% >= 25%）松手 -> 自动补全至 1 并提交翻页
    frames.length = 0;
    turn.beginPointer(340, 400, "touch");
    perfNow += 20;
    expect(turn.movePointer(210, 401, "touch")).toBe(true);
    perfNow += 20;
    turn.endPointer(210, "touch");
    expect(turn.phase.value).toBe("animating");
    flushFrames(60, 8);
    expect(turn.phase.value).toBe("idle");
    expect(onCommit).toHaveBeenCalledTimes(1);
    expect(onCommit).toHaveBeenCalledWith("next", "page", undefined);
    expect(frames[frames.length - 1].progress).toBeCloseTo(1, 4);

    // 3. 跨章边界触发动画翻页
    boundary = "chapter";
    const res = turn.triggerAnimatedTurn("next" as TurnDirection);
    expect(res).toBe("animated");
    flushFrames(60, 8);
    expect(onCommit).toHaveBeenCalledTimes(2);
    expect(onCommit).toHaveBeenLastCalledWith("next", "chapter", undefined);
    expect(onSettle).toHaveBeenCalledTimes(3);
  });
});
