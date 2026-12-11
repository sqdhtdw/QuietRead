import { onBeforeUnmount, ref } from "vue";

const CHAPTER_PAUSE_MS = 1200;
const MAX_FRAME_DT_SEC = 0.1;
const SCROLL_END_EPSILON = 1.5;

interface UseAutoReadOptions {
  isPaginated: () => boolean;
  getScrollContainer: () => HTMLElement | null;
  getScrollSpeed: () => number;
  getFlipIntervalSec: () => number;
  canRun: () => boolean;
  hasNextChapter: () => boolean;
  turnNextPage: () => "turned" | "chapter" | "end";
  isAtPaginatedEnd: () => boolean;
  advanceToNextChapter: () => Promise<boolean>;
  onReachBookEnd: () => void;
}

export function useAutoRead(options: UseAutoReadOptions) {
  const active = ref(false);
  const paused = ref(false);
  const waitingNextChapter = ref(false);
  const flipRemainingSec = ref(0);
  const flipProgress = ref(0);

  let rafId: number | null = null;
  let lastFrameTs = 0;
  let subpixelCarry = 0;
  let flipElapsedMs = 0;
  let chapterPauseElapsedMs = 0;
  let advancingChapter = false;

  function cancelLoop() {
    if (rafId !== null) {
      window.cancelAnimationFrame(rafId);
      rafId = null;
    }
    lastFrameTs = 0;
  }

  function syncFlipDisplay() {
    const intervalMs = Math.max(2000, options.getFlipIntervalSec() * 1000);
    const remainingMs = Math.max(0, intervalMs - flipElapsedMs);
    flipRemainingSec.value = Math.ceil(remainingMs / 1000);
    flipProgress.value = Math.min(1, Math.max(0, flipElapsedMs / intervalMs));
  }

  function resetFlipTimer() {
    flipElapsedMs = 0;
    chapterPauseElapsedMs = 0;
    waitingNextChapter.value = false;
    syncFlipDisplay();
  }

  function finishAtBookEnd() {
    waitingNextChapter.value = false;
    chapterPauseElapsedMs = 0;
    advancingChapter = false;
    paused.value = true;
    cancelLoop();
    options.onReachBookEnd();
  }

  function triggerChapterAdvance() {
    if (advancingChapter) return;
    if (!options.hasNextChapter()) {
      finishAtBookEnd();
      return;
    }
    advancingChapter = true;
    waitingNextChapter.value = true;
    void options
      .advanceToNextChapter()
      .then((ok) => {
        advancingChapter = false;
        waitingNextChapter.value = false;
        chapterPauseElapsedMs = 0;
        subpixelCarry = 0;
        flipElapsedMs = 0;
        syncFlipDisplay();
        if (!ok && active.value) {
          paused.value = true;
          cancelLoop();
        }
      })
      .catch(() => {
        advancingChapter = false;
        waitingNextChapter.value = false;
        if (active.value) {
          paused.value = true;
          cancelLoop();
        }
      });
  }

  function stepFrame(now: number) {
    rafId = null;
    if (!active.value || paused.value) {
      return;
    }
    if (!options.canRun()) {
      pause();
      return;
    }

    if (lastFrameTs === 0) {
      lastFrameTs = now;
      rafId = window.requestAnimationFrame(stepFrame);
      return;
    }

    const dtSec = Math.min(MAX_FRAME_DT_SEC, Math.max(0, (now - lastFrameTs) / 1000));
    const dtMs = dtSec * 1000;
    lastFrameTs = now;

    if (advancingChapter) {
      rafId = window.requestAnimationFrame(stepFrame);
      return;
    }

    if (options.isPaginated()) {
      if (waitingNextChapter.value) {
        chapterPauseElapsedMs += dtMs;
        flipProgress.value = 1;
        flipRemainingSec.value = 0;
        if (chapterPauseElapsedMs >= CHAPTER_PAUSE_MS) {
          triggerChapterAdvance();
        }
      } else {
        const intervalMs = Math.max(2000, options.getFlipIntervalSec() * 1000);
        flipElapsedMs += dtMs;
        syncFlipDisplay();
        if (flipElapsedMs >= intervalMs) {
          flipElapsedMs = 0;
          if (options.isAtPaginatedEnd()) {
            if (!options.hasNextChapter()) {
              finishAtBookEnd();
              return;
            }
            waitingNextChapter.value = true;
            chapterPauseElapsedMs = 0;
            flipProgress.value = 1;
            flipRemainingSec.value = 0;
          } else {
            const outcome = options.turnNextPage();
            if (outcome === "end") {
              finishAtBookEnd();
              return;
            }
            syncFlipDisplay();
          }
        }
      }
      rafId = window.requestAnimationFrame(stepFrame);
      return;
    }

    // 上下滚动模式：使用亚像素浮点累加器，避免高刷屏小数位移被取整归零
    const el = options.getScrollContainer();
    if (!el) {
      pause();
      return;
    }
    const maxScroll = Math.max(0, el.scrollHeight - el.clientHeight);
    if (el.scrollTop >= maxScroll - SCROLL_END_EPSILON) {
      if (!options.hasNextChapter()) {
        finishAtBookEnd();
        return;
      }
      waitingNextChapter.value = true;
      subpixelCarry = 0;
      chapterPauseElapsedMs += dtMs;
      if (chapterPauseElapsedMs >= CHAPTER_PAUSE_MS) {
        triggerChapterAdvance();
      }
    } else {
      waitingNextChapter.value = false;
      chapterPauseElapsedMs = 0;
      const speed = Math.min(240, Math.max(15, options.getScrollSpeed()));
      subpixelCarry += speed * dtSec;
      if (subpixelCarry >= 1 - 1e-6) {
        const deltaPx = Math.max(1, Math.floor(subpixelCarry + 1e-6));
        subpixelCarry = Math.max(0, subpixelCarry - deltaPx);
        el.scrollTop = Math.min(maxScroll, el.scrollTop + deltaPx);
      }
    }

    rafId = window.requestAnimationFrame(stepFrame);
  }

  function ensureLoop() {
    if (rafId !== null) return;
    lastFrameTs = 0;
    rafId = window.requestAnimationFrame(stepFrame);
  }

  function start() {
    if (!options.canRun()) return;
    active.value = true;
    paused.value = false;
    waitingNextChapter.value = false;
    advancingChapter = false;
    subpixelCarry = 0;
    flipElapsedMs = 0;
    chapterPauseElapsedMs = 0;
    syncFlipDisplay();
    ensureLoop();
  }

  function pause() {
    if (!active.value || paused.value) return;
    paused.value = true;
    waitingNextChapter.value = false;
    chapterPauseElapsedMs = 0;
    subpixelCarry = 0;
    cancelLoop();
  }

  function resume() {
    if (!active.value) {
      start();
      return;
    }
    if (!paused.value || !options.canRun()) return;
    paused.value = false;
    subpixelCarry = 0;
    chapterPauseElapsedMs = 0;
    waitingNextChapter.value = false;
    syncFlipDisplay();
    ensureLoop();
  }

  function toggle() {
    if (!active.value) {
      start();
    } else if (paused.value) {
      resume();
    } else {
      pause();
    }
  }

  function stop() {
    active.value = false;
    paused.value = false;
    waitingNextChapter.value = false;
    advancingChapter = false;
    subpixelCarry = 0;
    flipElapsedMs = 0;
    chapterPauseElapsedMs = 0;
    flipRemainingSec.value = 0;
    flipProgress.value = 0;
    cancelLoop();
  }

  onBeforeUnmount(() => {
    cancelLoop();
  });

  return {
    active,
    paused,
    waitingNextChapter,
    flipRemainingSec,
    flipProgress,
    start,
    pause,
    resume,
    toggle,
    stop,
    resetFlipTimer,
  };
}
