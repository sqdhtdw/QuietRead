import { onBeforeUnmount, onMounted } from "vue";
import { recordReadingHeartbeat } from "@/api/reader";

const TICK_INTERVAL_MS = 1000;
const FLUSH_THRESHOLD_SECONDS = 30;
const INACTIVITY_LIMIT_MS = 60_000;
const MAX_RETRY_BUFFER_SECONDS = 600;
const ACTIVITY_EVENTS = ["mousemove", "mousedown", "wheel", "keydown", "touchstart"] as const;

interface UseReadingTrackerOptions {
  isActive: () => boolean;
  isTtsPlaying: () => boolean;
  isAutoReading: () => boolean;
}

/** 防挂机阅读时长与翻章追踪：常规阅读要求可见、聚焦且 60s 内有交互；自动阅读（可见）与听书（含后台）免交互限制 */
export function useReadingTracker(options: UseReadingTrackerOptions) {
  let timerId: number | null = null;
  let lastActivityAt = Date.now();
  let windowFocused =
    typeof document !== "undefined" && typeof document.hasFocus === "function"
      ? document.hasFocus()
      : true;
  let pendingSeconds = 0;
  let pendingChapters = 0;
  let secondsSinceFlush = 0;
  let flushing = false;

  function markActivity() {
    lastActivityAt = Date.now();
  }

  function handleFocus() {
    windowFocused = true;
    markActivity();
  }

  function handleBlur() {
    windowFocused = false;
    void flush();
  }

  function handleVisibilityChange() {
    if (document.visibilityState === "visible") {
      markActivity();
    } else {
      void flush();
    }
  }

  function handleBeforeUnload() {
    void flush();
  }

  async function flush(): Promise<void> {
    if (flushing) return;
    if (pendingSeconds <= 0 && pendingChapters <= 0) return;
    const secs = pendingSeconds;
    const chs = pendingChapters;
    pendingSeconds = 0;
    pendingChapters = 0;
    secondsSinceFlush = 0;
    flushing = true;
    try {
      await recordReadingHeartbeat(secs, chs);
    } catch {
      // 上报失败时在上限内回填待发队列，避免偶发失败丢数或无限累积
      if (pendingSeconds + secs <= MAX_RETRY_BUFFER_SECONDS) {
        pendingSeconds += secs;
      }
      if (pendingChapters + chs <= 100) {
        pendingChapters += chs;
      }
    } finally {
      flushing = false;
    }
  }

  function tick() {
    if (!options.isActive()) return;
    const isVisible = document.visibilityState === "visible";
    const ttsPlaying = options.isTtsPlaying();
    const autoReading = isVisible && options.isAutoReading();
    const activeInteractive =
      isVisible && windowFocused && Date.now() - lastActivityAt <= INACTIVITY_LIMIT_MS;

    if (ttsPlaying || autoReading || activeInteractive) {
      pendingSeconds += 1;
      secondsSinceFlush += 1;
    } else if (pendingSeconds > 0 || pendingChapters > 0) {
      secondsSinceFlush += 1;
    }

    if ((pendingSeconds > 0 || pendingChapters > 0) && secondsSinceFlush >= FLUSH_THRESHOLD_SECONDS) {
      void flush();
    }
  }

  function recordChapterTurn() {
    if (!options.isActive()) return;
    pendingChapters += 1;
  }

  onMounted(() => {
    lastActivityAt = Date.now();
    for (const evt of ACTIVITY_EVENTS) {
      window.addEventListener(evt, markActivity, { passive: true });
    }
    window.addEventListener("focus", handleFocus);
    window.addEventListener("blur", handleBlur);
    window.addEventListener("beforeunload", handleBeforeUnload);
    document.addEventListener("visibilitychange", handleVisibilityChange);
    timerId = window.setInterval(tick, TICK_INTERVAL_MS);
  });

  onBeforeUnmount(() => {
    if (timerId !== null) {
      window.clearInterval(timerId);
      timerId = null;
    }
    for (const evt of ACTIVITY_EVENTS) {
      window.removeEventListener(evt, markActivity);
    }
    window.removeEventListener("focus", handleFocus);
    window.removeEventListener("blur", handleBlur);
    window.removeEventListener("beforeunload", handleBeforeUnload);
    document.removeEventListener("visibilitychange", handleVisibilityChange);
    void flush();
  });

  return {
    recordChapterTurn,
    flush,
  };
}
