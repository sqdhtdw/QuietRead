import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { toastStore } from "@/stores/toast";

const RATE_STORAGE_KEY = "quietread.tts.rate";
const VOICE_STORAGE_KEY = "quietread.tts.voiceURI";
const ACTIVE_CLASS = "is-tts-speaking";

const BLOCK_SELECTOR = "h1, h2, h3, h4, h5, h6, p, blockquote, li, figcaption";

export const TTS_RATES = [0.8, 0.9, 1.0, 1.1, 1.2, 1.4, 1.6, 1.8, 2.0] as const;

export type TtsSleepMode = "off" | "chapter" | "15" | "30" | "60";

export const TTS_SLEEP_OPTIONS: { value: TtsSleepMode; label: string }[] = [
  { value: "off", label: "定时关闭" },
  { value: "chapter", label: "读完本章停止" },
  { value: "15", label: "15 分钟" },
  { value: "30", label: "30 分钟" },
  { value: "60", label: "60 分钟" },
];

export interface TtsVoiceOption {
  voiceURI: string;
  name: string;
  lang: string;
  isChinese: boolean;
}

function readStoredRate(): number {
  try {
    const raw = Number(window.localStorage.getItem(RATE_STORAGE_KEY));
    if (Number.isFinite(raw) && raw >= 0.8 && raw <= 2.0) {
      return Math.round(raw * 10) / 10;
    }
  } catch {
    // 忽略存储不可用
  }
  return 1.0;
}

function readStoredVoice(): string {
  try {
    return window.localStorage.getItem(VOICE_STORAGE_KEY) ?? "";
  } catch {
    return "";
  }
}

function isChineseLang(lang: string): boolean {
  return lang.trim().toLowerCase().startsWith("zh");
}

function getReadableElements(container: HTMLElement): HTMLElement[] {
  const article = container.querySelector<HTMLElement>(".reader-article");
  if (!article) return [];

  const txtHeading = article.querySelector<HTMLElement>(".chapter-heading");
  const txtParas = article.querySelectorAll<HTMLElement>(".txt-paragraph");
  if (txtHeading || txtParas.length > 0) {
    const list: HTMLElement[] = [];
    if (txtHeading && (txtHeading.textContent ?? "").trim().length > 0) {
      list.push(txtHeading);
    }
    txtParas.forEach((el) => {
      if ((el.textContent ?? "").trim().length > 0) {
        list.push(el);
      }
    });
    return list;
  }

  const epubBody = article.querySelector<HTMLElement>(".epub-body");
  if (!epubBody) return [];

  const candidates = Array.from(epubBody.querySelectorAll<HTMLElement>(BLOCK_SELECTOR));
  return candidates.filter((el) => {
    // 跳过包含嵌套可读块元素的容器（如 blockquote > p），避免同一段被重复朗读
    if (el.querySelector(BLOCK_SELECTOR)) {
      return false;
    }
    return (el.textContent ?? "").replace(/\s+/g, " ").trim().length > 0;
  });
}

interface UseTtsOptions {
  getContainer: () => HTMLElement | null;
  onChapterEnded: () => Promise<boolean>;
  revealElement?: (el: HTMLElement) => void;
  isElementVisible?: (el: HTMLElement, container: HTMLElement) => boolean;
}

export function useTts(options: UseTtsOptions) {
  const isSupported = typeof window !== "undefined" && "speechSynthesis" in window;
  const visible = ref(false);
  const isPlaying = ref(false);
  const isPaused = ref(false);
  const rate = ref(readStoredRate());
  const selectedVoiceURI = ref(readStoredVoice());
  const voices = ref<TtsVoiceOption[]>([]);
  const currentIndex = ref(0);
  const totalSegments = ref(0);
  const sleepMode = ref<TtsSleepMode>("off");
  const sleepRemainingSec = ref(0);

  let rawVoices: SpeechSynthesisVoice[] = [];
  let segments: HTMLElement[] = [];
  let highlightedEl: HTMLElement | null = null;
  let sessionId = 0;
  let sleepDeadlineMs = 0;
  let sleepTimerId: number | null = null;

  function clearSleepTimer() {
    if (sleepTimerId !== null) {
      window.clearInterval(sleepTimerId);
      sleepTimerId = null;
    }
    sleepDeadlineMs = 0;
    sleepRemainingSec.value = 0;
    sleepMode.value = "off";
  }

  function tickSleepTimer() {
    if (sleepDeadlineMs <= 0) {
      clearSleepTimer();
      return;
    }
    const remainingMs = sleepDeadlineMs - Date.now();
    if (remainingMs <= 0) {
      clearSleepTimer();
      stop(false);
      toastStore.info("睡眠定时已到，已停止朗读");
      return;
    }
    sleepRemainingSec.value = Math.ceil(remainingMs / 1000);
  }

  function setSleepTimer(mode: TtsSleepMode) {
    clearSleepTimer();
    sleepMode.value = mode;
    if (mode === "off" || mode === "chapter") {
      return;
    }
    const minutes = Number(mode);
    if (!Number.isFinite(minutes) || minutes <= 0) {
      sleepMode.value = "off";
      return;
    }
    sleepDeadlineMs = Date.now() + minutes * 60_000;
    sleepRemainingSec.value = minutes * 60;
    sleepTimerId = window.setInterval(tickSleepTimer, 250);
  }

  const hasChineseVoice = computed(() => voices.value.some((v) => v.isChinese));

  function clearHighlight() {
    if (highlightedEl) {
      highlightedEl.classList.remove(ACTIVE_CLASS);
      highlightedEl = null;
    }
  }

  function applyHighlight(el: HTMLElement | undefined) {
    clearHighlight();
    if (!el || !el.isConnected) return;
    el.classList.add(ACTIVE_CLASS);
    highlightedEl = el;
    if (options.revealElement) {
      options.revealElement(el);
    } else {
      el.scrollIntoView({ behavior: "smooth", block: "center" });
    }
  }

  function refreshVoices() {
    if (!isSupported) return;
    const list = window.speechSynthesis.getVoices();
    rawVoices = list;
    const mapped: TtsVoiceOption[] = list.map((v) => ({
      voiceURI: v.voiceURI,
      name: v.name,
      lang: v.lang,
      isChinese: isChineseLang(v.lang),
    }));
    mapped.sort((a, b) => {
      if (a.isChinese !== b.isChinese) return a.isChinese ? -1 : 1;
      const aCn = a.lang.toLowerCase().includes("cn") ? 0 : 1;
      const bCn = b.lang.toLowerCase().includes("cn") ? 0 : 1;
      if (aCn !== bCn) return aCn - bCn;
      return a.name.localeCompare(b.name, "zh-CN");
    });
    voices.value = mapped;

    if (
      mapped.length > 0 &&
      !mapped.some((v) => v.voiceURI === selectedVoiceURI.value)
    ) {
      selectedVoiceURI.value = mapped[0].voiceURI;
    }
  }

  function collectSegments(): boolean {
    const container = options.getContainer();
    if (!container) {
      segments = [];
      totalSegments.value = 0;
      return false;
    }
    segments = getReadableElements(container);
    totalSegments.value = segments.length;
    return segments.length > 0;
  }

  function findFirstVisibleSegmentIndex(container: HTMLElement): number {
    if (options.isElementVisible) {
      for (let i = 0; i < segments.length; i += 1) {
        if (options.isElementVisible(segments[i], container)) {
          return i;
        }
      }
      return 0;
    }
    const topEdge = container.getBoundingClientRect().top;
    for (let i = 0; i < segments.length; i += 1) {
      if (segments[i].getBoundingClientRect().bottom > topEdge + 12) {
        return i;
      }
    }
    return 0;
  }

  function cancelSpeech() {
    sessionId += 1;
    if (isSupported) {
      window.speechSynthesis.cancel();
    }
  }

  function speakSegment(index: number) {
    if (!isSupported) return;
    if (index < 0 || index >= segments.length) {
      void handleEndOfChapter();
      return;
    }

    const el = segments[index];
    const text = (el?.textContent ?? "").replace(/\s+/g, " ").trim();
    if (!text) {
      speakSegment(index + 1);
      return;
    }

    cancelSpeech();
    const activeSession = sessionId;
    currentIndex.value = index;
    isPlaying.value = true;
    isPaused.value = false;
    applyHighlight(el);

    const utterance = new SpeechSynthesisUtterance(text);
    utterance.rate = rate.value;
    const chosen = rawVoices.find((v) => v.voiceURI === selectedVoiceURI.value);
    if (chosen) {
      utterance.voice = chosen;
      utterance.lang = chosen.lang;
    } else {
      utterance.lang = "zh-CN";
    }

    utterance.onend = () => {
      if (activeSession !== sessionId) return;
      if (index + 1 < segments.length) {
        speakSegment(index + 1);
      } else {
        void handleEndOfChapter();
      }
    };

    utterance.onerror = (event) => {
      if (activeSession !== sessionId) return;
      if (event.error === "canceled" || event.error === "interrupted") return;
      isPlaying.value = false;
      isPaused.value = true;
      toastStore.error("朗读中断，请检查系统语音服务是否正常");
    };

    window.speechSynthesis.speak(utterance);
  }

  async function handleEndOfChapter() {
    const activeSession = sessionId;
    clearHighlight();
    if (sleepMode.value === "chapter") {
      clearSleepTimer();
      cancelSpeech();
      isPlaying.value = false;
      isPaused.value = false;
      toastStore.info("本章朗读完毕，已按定时停止");
      return;
    }
    const moved = await options.onChapterEnded();
    if (activeSession !== sessionId) return;
    if (!moved) {
      isPlaying.value = false;
      isPaused.value = false;
      toastStore.info("已朗读至全书末尾");
    }
  }

  function startFromCurrentView() {
    if (!isSupported) {
      toastStore.error("当前环境不支持离线语音朗读");
      return;
    }
    refreshVoices();
    if (voices.value.length === 0) {
      toastStore.error("未检测到可用的 Windows 系统语音包，请先在系统设置中安装中文语音");
      return;
    }
    if (!collectSegments()) {
      toastStore.info("当前章节没有可朗读的正文内容");
      return;
    }
    visible.value = true;
    const container = options.getContainer();
    const startIdx = container ? findFirstVisibleSegmentIndex(container) : 0;
    speakSegment(startIdx);
  }

  function startFromBeginning() {
    if (!isSupported || !visible.value) return;
    if (!collectSegments()) {
      isPlaying.value = false;
      isPaused.value = false;
      return;
    }
    speakSegment(0);
  }

  function togglePanel() {
    if (visible.value) {
      stop(true);
    } else {
      startFromCurrentView();
    }
  }

  /** Windows WebView2 原生 pause/resume 对部分离线语音易卡死，改用取消队列并保留段号续读 */
  function togglePlayPause() {
    if (isPlaying.value) {
      cancelSpeech();
      isPlaying.value = false;
      isPaused.value = true;
      return;
    }
    if (!isSupported) {
      toastStore.error("当前环境不支持离线语音朗读");
      return;
    }
    refreshVoices();
    if (voices.value.length === 0) {
      toastStore.error("未检测到可用的 Windows 系统语音包，请先在系统设置中安装中文语音");
      return;
    }
    if (segments.length === 0 || !segments[0]?.isConnected) {
      if (!collectSegments()) {
        toastStore.info("当前章节没有可朗读的正文内容");
        return;
      }
    }
    const target = Math.min(Math.max(0, currentIndex.value), segments.length - 1);
    speakSegment(target);
  }

  function prevSegment() {
    if (!visible.value || segments.length === 0) return;
    const target = Math.max(0, currentIndex.value - 1);
    speakSegment(target);
  }

  function nextSegment() {
    if (!visible.value || segments.length === 0) return;
    if (currentIndex.value + 1 < segments.length) {
      speakSegment(currentIndex.value + 1);
    } else {
      void handleEndOfChapter();
    }
  }

  function setRate(nextRate: number) {
    const clamped = Math.round(Math.min(2.0, Math.max(0.8, nextRate)) * 10) / 10;
    rate.value = clamped;
    try {
      window.localStorage.setItem(RATE_STORAGE_KEY, String(clamped));
    } catch {
      // 忽略存储不可用
    }
    if (isPlaying.value) {
      speakSegment(currentIndex.value);
    }
  }

  function setVoice(voiceURI: string) {
    selectedVoiceURI.value = voiceURI;
    try {
      window.localStorage.setItem(VOICE_STORAGE_KEY, voiceURI);
    } catch {
      // 忽略存储不可用
    }
    if (isPlaying.value) {
      speakSegment(currentIndex.value);
    }
  }

  function stop(hideBar = true) {
    cancelSpeech();
    clearHighlight();
    isPlaying.value = false;
    isPaused.value = false;
    currentIndex.value = 0;
    segments = [];
    totalSegments.value = 0;
    if (hideBar) {
      clearSleepTimer();
      visible.value = false;
    }
  }

  function handleBeforeUnload() {
    stop(false);
  }

  onMounted(() => {
    if (!isSupported) return;
    refreshVoices();
    window.speechSynthesis.addEventListener("voiceschanged", refreshVoices);
    window.addEventListener("beforeunload", handleBeforeUnload);
  });

  onBeforeUnmount(() => {
    stop(true);
    if (isSupported) {
      window.speechSynthesis.removeEventListener("voiceschanged", refreshVoices);
    }
    window.removeEventListener("beforeunload", handleBeforeUnload);
  });

  return {
    visible,
    isPlaying,
    isPaused,
    rate,
    selectedVoiceURI,
    voices,
    hasChineseVoice,
    currentIndex,
    totalSegments,
    sleepMode,
    sleepRemainingSec,
    togglePanel,
    togglePlayPause,
    startFromBeginning,
    prevSegment,
    nextSegment,
    setRate,
    setVoice,
    setSleepTimer,
    stop,
  };
}
