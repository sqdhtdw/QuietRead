import { getCurrentInstance, onBeforeUnmount, ref } from "vue";
import type { PageTurnMode } from "@/types";

export type TurnDirection = "next" | "prev";
export type TurnPhase = "idle" | "dragging" | "animating";
export type TurnBoundaryKind = "page" | "chapter" | "blocked";
export type ActiveTurnStyle = Exclude<PageTurnMode, "scroll">;
export type TapZone = "prev" | "center" | "next";

/** 触摸与长按划词保护死区（8~10px），避免静止点击或长按唤起系统选词菜单被拦截 */
export const GESTURE_DEADZONE_PX = 10;
/** 屏幕最左侧系统返回手势保护带（16~20px），忽略边缘起手拖动且不影响左侧 30% 点击热区 */
export const LEFT_EDGE_GUARD_PX = 18;
export const HORIZONTAL_LOCK_RATIO = 1.2;
export const COMMIT_DISTANCE_RATIO = 0.25;
export const COMMIT_FLICK_VELOCITY_PX_PER_MS = 0.45;
export const CANCEL_FLICK_VELOCITY_PX_PER_MS = 0.35;
export const COMMIT_FLICK_MIN_DX_PX = 18;
export const TAP_SIDE_ZONE_RATIO = 0.3;
export const MIN_TURN_DURATION_MS = 260;
export const MAX_TURN_DURATION_MS = 300;
export const MOBILE_MOUSE_DRAG_MAX_WIDTH = 640;

const CHAPTER_DRAG_DAMPING = 0.72;
const CHAPTER_DRAG_MAX_PROGRESS = 0.85;
const BLOCKED_DRAG_MAX_PROGRESS = 0.16;
const BLOCKED_RUBBER_K = 0.55;
const CANCEL_FLICK_MAX_RATIO = 0.65;
const VELOCITY_STALE_MS = 120;

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

/** 精确求解 cubic-bezier(0.22, 1, 0.36, 1)，与苹果系统回弹/补全手感一致 */
export function cubicBezierOut(x: number): number {
  const clamped = clamp(x, 0, 1);
  if (clamped === 0 || clamped === 1) return clamped;

  const p1x = 0.22;
  const p1y = 1.0;
  const p2x = 0.36;
  const p2y = 1.0;

  const sampleX = (t: number) =>
    ((1 - 3 * p2x + 3 * p1x) * t * t * t) + ((3 * p2x - 6 * p1x) * t * t) + (3 * p1x * t);
  const sampleDX = (t: number) =>
    (3 * (1 - 3 * p2x + 3 * p1x) * t * t) + (2 * (3 * p2x - 6 * p1x) * t) + (3 * p1x);
  const sampleY = (t: number) =>
    ((1 - 3 * p2y + 3 * p1y) * t * t * t) + ((3 * p2y - 6 * p1y) * t * t) + (3 * p1y * t);

  let t = clamped;
  for (let i = 0; i < 5; i += 1) {
    const dx = sampleDX(t);
    if (Math.abs(dx) < 1e-6) break;
    t = clamp(t - (sampleX(t) - clamped) / dx, 0, 1);
  }
  return clamp(sampleY(t), 0, 1);
}

/** 三段式点击热区：左侧 30% 上一页、中间 40% 工具栏、右侧 30% 下一页 */
export function classifyTapZone(relX: number): TapZone {
  if (relX < TAP_SIDE_ZONE_RATIO) return "prev";
  if (relX > 1 - TAP_SIDE_ZONE_RATIO) return "next";
  return "center";
}

/** 仅在移动端窄屏（< 640px）允许鼠标左键拖拽预览；桌面宽屏保留原生左键划词 */
export function canUseMouseDrag(viewportWidth: number): boolean {
  return viewportWidth < MOBILE_MOUSE_DRAG_MAX_WIDTH;
}

/** 距屏幕最左侧 <= 18px 的起手位置留给 iOS 系统边缘返回手势，不触发水平翻页拖拽 */
export function isInLeftEdgeGuard(clientX: number): boolean {
  return clientX >= 0 && clientX <= LEFT_EDGE_GUARD_PX;
}

/** 判断位移是否突破死区并锁定为横向或纵向手势 */
export function evaluateGestureLock(dx: number, dy: number): "pending" | "horizontal" | "vertical" {
  const absX = Math.abs(dx);
  const absY = Math.abs(dy);
  if (absX < GESTURE_DEADZONE_PX && absY < GESTURE_DEADZONE_PX) {
    return "pending";
  }
  if (absX >= GESTURE_DEADZONE_PX && absX >= absY * HORIZONTAL_LOCK_RATIO) {
    return "horizontal";
  }
  if (absY >= GESTURE_DEADZONE_PX && absY > absX) {
    return "vertical";
  }
  return "pending";
}

/** 计算跟手拖拽时的归一化进度（边界采用非线性橡皮筋阻力，跨章叠加柔和阻尼） */
export function computeDragProgress(
  absDx: number,
  viewportWidth: number,
  boundaryKind: TurnBoundaryKind,
): number {
  const width = Math.max(120, Math.floor(viewportWidth));
  const raw = Math.max(0, absDx) / width;
  if (boundaryKind === "blocked") {
    return clamp(
      BLOCKED_DRAG_MAX_PROGRESS * (raw / (raw + BLOCKED_RUBBER_K)),
      0,
      BLOCKED_DRAG_MAX_PROGRESS,
    );
  }
  if (boundaryKind === "chapter") {
    return clamp(raw * CHAPTER_DRAG_DAMPING, 0, CHAPTER_DRAG_MAX_PROGRESS);
  }
  return clamp(raw, 0, 1);
}

/** 松手判定：位移超屏宽 25% 或快速轻扫达标则补全翻页，途中反拉回甩或边界阻尼则平滑回弹 */
export function shouldCommitPageTurn(
  rawDistanceRatio: number,
  sameDirectionVelocityPxPerMs: number,
  absDx: number,
  boundaryKind: TurnBoundaryKind,
): boolean {
  if (boundaryKind === "blocked") return false;
  if (
    sameDirectionVelocityPxPerMs <= -CANCEL_FLICK_VELOCITY_PX_PER_MS &&
    rawDistanceRatio < CANCEL_FLICK_MAX_RATIO
  ) {
    return false;
  }
  if (rawDistanceRatio >= COMMIT_DISTANCE_RATIO) return true;
  return (
    absDx >= COMMIT_FLICK_MIN_DX_PX &&
    sameDirectionVelocityPxPerMs >= COMMIT_FLICK_VELOCITY_PX_PER_MS
  );
}

/** 严格落在 260ms ~ 300ms 区间的补全/回弹时长，兼顾 120Hz 跟手感与清脆收尾 */
export function computeAnimationDurationMs(fromProgress: number, toProgress: number): number {
  const span = clamp(Math.abs(toProgress - fromProgress), 0, 1);
  return Math.round(MIN_TURN_DURATION_MS + (MAX_TURN_DURATION_MS - MIN_TURN_DURATION_MS) * span);
}

export interface TurnFrameInfo {
  progress: number;
  direction: TurnDirection;
  style: ActiveTurnStyle;
  boundaryKind: TurnBoundaryKind;
}

export interface UsePageTurnOptions {
  isEnabled: () => boolean;
  getTurnStyle: () => ActiveTurnStyle;
  getViewportWidth: () => number;
  resolveBoundary: (direction: TurnDirection) => TurnBoundaryKind;
  isReducedMotion?: () => boolean;
  onBeginTurn: (
    direction: TurnDirection,
    style: ActiveTurnStyle,
    boundaryKind: TurnBoundaryKind,
    explicitTargetPage?: number,
  ) => boolean;
  onFrame: (info: TurnFrameInfo) => void;
  onCommitTurn: (
    direction: TurnDirection,
    boundaryKind: TurnBoundaryKind,
    explicitTargetPage?: number,
  ) => void;
  onCancelTurn: () => void;
  onSettleEnd: () => void;
}

export function usePageTurn(options: UsePageTurnOptions) {
  const phase = ref<TurnPhase>("idle");
  const activeDirection = ref<TurnDirection>("next");
  const activeStyle = ref<ActiveTurnStyle>("curl");
  const activeBoundary = ref<TurnBoundaryKind>("page");

  let currentProgress = 0;
  let rafId: number | null = null;
  let animFrom = 0;
  let animTo = 0;
  let animStartTs = 0;
  let animDurationMs = 300;
  let animCommit = false;
  let activeExplicitTarget: number | undefined;

  // 手势追踪字段
  let tracking = false;
  let trackingSource: "touch" | "mouse" | null = null;
  let startX = 0;
  let startY = 0;
  let lastX = 0;
  let lastMoveTs = 0;
  let prevX = 0;
  let prevMoveTs = 0;
  let lockState: "pending" | "horizontal" | "vertical" = "pending";
  let suppressClickUntil = 0;

  function cancelRaf() {
    if (rafId !== null) {
      window.cancelAnimationFrame(rafId);
      rafId = null;
    }
  }

  function resetTracking() {
    tracking = false;
    trackingSource = null;
    lockState = "pending";
  }

  function finishAnimation(commit: boolean) {
    cancelRaf();
    const dir = activeDirection.value;
    const boundary = activeBoundary.value;
    const explicitTarget = activeExplicitTarget;
    activeExplicitTarget = undefined;
    phase.value = "idle";
    currentProgress = 0;
    if (commit) {
      options.onCommitTurn(dir, boundary, explicitTarget);
    } else {
      options.onCancelTurn();
    }
    options.onSettleEnd();
  }

  /** 若前序动画尚未结束又发起新翻页，立刻提交前序状态避免连续翻页卡滞 */
  function flushActiveTransition() {
    if (phase.value === "animating") {
      finishAnimation(animCommit);
    } else if (phase.value === "dragging") {
      resetTracking();
      finishAnimation(false);
    }
  }

  function stepAnimation(now: number) {
    rafId = null;
    if (phase.value !== "animating") return;
    const elapsed = Math.max(0, now - animStartTs);
    const t = animDurationMs <= 0 ? 1 : clamp(elapsed / animDurationMs, 0, 1);
    const eased = cubicBezierOut(t);
    currentProgress = animFrom + (animTo - animFrom) * eased;
    options.onFrame({
      progress: currentProgress,
      direction: activeDirection.value,
      style: activeStyle.value,
      boundaryKind: activeBoundary.value,
    });
    if (t >= 1) {
      finishAnimation(animCommit);
      return;
    }
    rafId = window.requestAnimationFrame(stepAnimation);
  }

  function startSettleAnimation(toProgress: number, commit: boolean) {
    cancelRaf();
    if (options.isReducedMotion?.()) {
      currentProgress = toProgress;
      options.onFrame({
        progress: currentProgress,
        direction: activeDirection.value,
        style: activeStyle.value,
        boundaryKind: activeBoundary.value,
      });
      finishAnimation(commit);
      return;
    }

    phase.value = "animating";
    animFrom = currentProgress;
    animTo = toProgress;
    animCommit = commit;
    animDurationMs = computeAnimationDurationMs(animFrom, animTo);
    animStartTs = performance.now();
    rafId = window.requestAnimationFrame(stepAnimation);
  }

  /** 程序触发带动画翻页（点击左右热区、方向键、空格、TTS 跨页、自动阅读） */
  function triggerAnimatedTurn(
    direction: TurnDirection,
    explicitTargetPage?: number,
  ): "animated" | "immediate" | "blocked" {
    if (!options.isEnabled()) return "immediate";
    flushActiveTransition();

    const boundary: TurnBoundaryKind =
      explicitTargetPage !== undefined ? "page" : options.resolveBoundary(direction);
    if (boundary === "blocked") {
      return "blocked";
    }

    const style = options.getTurnStyle();
    if (options.isReducedMotion?.()) {
      options.onCommitTurn(direction, boundary, explicitTargetPage);
      return "immediate";
    }

    const prepared = options.onBeginTurn(direction, style, boundary, explicitTargetPage);
    if (!prepared) {
      options.onCommitTurn(direction, boundary, explicitTargetPage);
      return "immediate";
    }

    activeDirection.value = direction;
    activeStyle.value = style;
    activeBoundary.value = boundary;
    activeExplicitTarget = explicitTargetPage;
    currentProgress = 0;
    options.onFrame({
      progress: 0,
      direction,
      style,
      boundaryKind: boundary,
    });
    startSettleAnimation(1, true);
    return "animated";
  }

  function beginPointer(clientX: number, clientY: number, source: "touch" | "mouse") {
    if (!options.isEnabled()) return;
    if (isInLeftEdgeGuard(clientX)) return;
    if (phase.value === "animating") {
      flushActiveTransition();
    }
    tracking = true;
    trackingSource = source;
    startX = clientX;
    startY = clientY;
    lastX = clientX;
    prevX = clientX;
    const now = performance.now();
    lastMoveTs = now;
    prevMoveTs = now;
    lockState = "pending";
  }

  /** 返回 true 表示已锁定横向翻页手势（调用方应 preventDefault） */
  function movePointer(clientX: number, clientY: number, source: "touch" | "mouse"): boolean {
    if (!tracking || trackingSource !== source || !options.isEnabled()) return false;

    const dx = clientX - startX;
    const dy = clientY - startY;

    if (lockState === "pending") {
      const decision = evaluateGestureLock(dx, dy);
      if (decision === "vertical") {
        resetTracking();
        return false;
      }
      if (decision !== "horizontal") {
        return false;
      }

      const direction: TurnDirection = dx < 0 ? "next" : "prev";
      const boundary = options.resolveBoundary(direction);
      const style = options.getTurnStyle();
      const prepared = options.onBeginTurn(direction, style, boundary);
      if (!prepared) {
        resetTracking();
        return false;
      }

      lockState = "horizontal";
      activeDirection.value = direction;
      activeStyle.value = style;
      activeBoundary.value = boundary;
      phase.value = "dragging";
    }

    if (lockState !== "horizontal") return false;

    const now = performance.now();
    if (now - lastMoveTs >= 8) {
      prevX = lastX;
      prevMoveTs = lastMoveTs;
      lastX = clientX;
      lastMoveTs = now;
    }

    // 跟手拖拽时严格沿锁定方向计算位移，反向拖回原位钳制为 0
    const directionalDx = activeDirection.value === "next" ? Math.max(0, -dx) : Math.max(0, dx);
    currentProgress = computeDragProgress(
      directionalDx,
      options.getViewportWidth(),
      activeBoundary.value,
    );
    options.onFrame({
      progress: currentProgress,
      direction: activeDirection.value,
      style: activeStyle.value,
      boundaryKind: activeBoundary.value,
    });
    return true;
  }

  function endPointer(clientX: number, source: "touch" | "mouse", canceled = false) {
    if (!tracking || trackingSource !== source) return;
    const wasHorizontal = lockState === "horizontal" && phase.value === "dragging";
    const endDx = clientX - startX;
    const now = performance.now();
    resetTracking();

    if (!wasHorizontal) {
      return;
    }

    suppressClickUntil = now + 260;
    if (canceled) {
      startSettleAnimation(0, false);
      return;
    }

    const directionalDx = activeDirection.value === "next" ? Math.max(0, -endDx) : Math.max(0, endDx);
    const width = Math.max(120, Math.floor(options.getViewportWidth()));
    const rawRatio = directionalDx / width;

    const dt = Math.max(1, now - prevMoveTs);
    const deltaSincePrev = clientX - prevX;
    const sameDirectionVelocity =
      now - lastMoveTs > VELOCITY_STALE_MS
        ? 0
        : activeDirection.value === "next"
          ? -deltaSincePrev / dt
          : deltaSincePrev / dt;

    const commit = shouldCommitPageTurn(
      rawRatio,
      sameDirectionVelocity,
      directionalDx,
      activeBoundary.value,
    );
    const targetProgress = commit ? 1 : 0;
    startSettleAnimation(targetProgress, commit);
  }

  /** 仅在拖拽期及拖拽松手防幽灵点击窗口拦截 click；动画补全期允许连点打断并立即落定衔接下一页 */
  function shouldSuppressClick(): boolean {
    return phase.value === "dragging" || performance.now() < suppressClickUntil;
  }

  function abort() {
    cancelRaf();
    resetTracking();
    activeExplicitTarget = undefined;
    if (phase.value !== "idle") {
      phase.value = "idle";
      currentProgress = 0;
      options.onCancelTurn();
      options.onSettleEnd();
    }
  }

  if (getCurrentInstance()) {
    onBeforeUnmount(() => {
      cancelRaf();
    });
  }

  return {
    phase,
    activeDirection,
    activeStyle,
    activeBoundary,
    triggerAnimatedTurn,
    beginPointer,
    movePointer,
    endPointer,
    flushActiveTransition,
    shouldSuppressClick,
    abort,
  };
}
