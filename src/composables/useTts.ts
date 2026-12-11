import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { formatApiError } from "@/api/client";
import {
  DEFAULT_EDGE_VOICES,
  listEdgeVoices,
  synthesizeTts,
  type EdgeVoiceInfo,
  type TtsSynthesizeResult,
} from "@/api/tts";
import { settingsStore } from "@/stores/settings";
import { toastStore } from "@/stores/toast";
import type { TtsEngineId } from "@/types";

const RATE_STORAGE_KEY = "quietread.tts.rate";
const VOICE_STORAGE_KEY = "quietread.tts.voiceURI";
const ACTIVE_CLASS = "is-tts-speaking";

const BLOCK_SELECTOR = "h1, h2, h3, h4, h5, h6, p, blockquote, li, figcaption";

export const TTS_RATES = [0.8, 0.9, 1.0, 1.1, 1.2, 1.4, 1.6, 1.8, 2.0] as const;

export const TTS_ENGINE_OPTIONS: { value: TtsEngineId; label: string }[] = [
  { value: "local", label: "本地离线" },
  { value: "edge", label: "微软自然" },
  { value: "custom", label: "自定义" },
];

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

interface PrefetchEntry {
  key: string;
  promise: Promise<TtsSynthesizeResult>;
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

/** 放宽本地系统音色优先归类：保留并优先展示 zh-CN / zh-TW / zh-HK 及 Multilingual 音色 */
export function isPreferredSystemVoice(lang: string, name: string): boolean {
  const normalizedLang = lang.trim().toLowerCase();
  if (
    normalizedLang === "zh-cn" ||
    normalizedLang === "zh-tw" ||
    normalizedLang === "zh-hk" ||
    normalizedLang.startsWith("zh")
  ) {
    return true;
  }
  return name.toLowerCase().includes("multilingual");
}

function systemVoiceRank(lang: string, name: string): number {
  const lowerLang = lang.trim().toLowerCase();
  if (lowerLang.startsWith("zh-cn") || lowerLang.startsWith("zh_cn") || lowerLang.includes("hans")) {
    return 0;
  }
  if (lowerLang.startsWith("zh-tw") || lowerLang.startsWith("zh_tw") || lowerLang.includes("hant")) {
    return 1;
  }
  if (lowerLang.startsWith("zh-hk") || lowerLang.startsWith("zh_hk")) {
    return 2;
  }
  if (lowerLang.startsWith("zh")) {
    return 3;
  }
  if (name.toLowerCase().includes("multilingual")) {
    return 4;
  }
  return 5;
}

function summarizeTtsError(err: unknown): string {
  const raw = formatApiError(err, "").trim();
  if (!raw) return "";
  const lower = raw.toLowerCase();
  if (raw.includes("403")) {
    return raw.length <= 28 ? raw : "403 鉴权被拒";
  }
  if (raw.includes("429")) return "429 请求限流";
  if (raw.includes("404")) return "404 接口不可用";
  if (raw.includes("超时") || lower.includes("timeout") || lower.includes("timed out")) {
    return "连接超时";
  }
  if (lower.includes("tls") || lower.includes("certificate")) {
    return "TLS 握手失败";
  }
  if (raw.includes("未返回有效音频") || raw.includes("空音频")) {
    return "未返回有效音频";
  }
  if (lower.includes("network") || lower.includes("offline") || raw.includes("连接失败")) {
    return "网络连接异常";
  }
  const chars = Array.from(raw);
  return chars.length <= 36 ? raw : `${chars.slice(0, 36).join("")}…`;
}

function base64ToBlob(base64: string, mimeType: string): Blob {
  const binary = window.atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) {
    bytes[i] = binary.charCodeAt(i);
  }
  return new Blob([bytes], { type: mimeType || "audio/mpeg" });
}

function getSegmentText(el: HTMLElement | undefined): string {
  return (el?.textContent ?? "").replace(/\s+/g, " ").trim();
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
  const isLocalSupported = typeof window !== "undefined" && "speechSynthesis" in window;
  const visible = ref(false);
  const isPlaying = ref(false);
  const isPaused = ref(false);
  const rate = ref(readStoredRate());
  const selectedVoiceURI = ref(readStoredVoice());
  const voices = ref<TtsVoiceOption[]>([]);
  const edgeVoices = ref<EdgeVoiceInfo[]>(DEFAULT_EDGE_VOICES);
  const fallbackToLocal = ref(false);
  const currentIndex = ref(0);
  const totalSegments = ref(0);
  const sleepMode = ref<TtsSleepMode>("off");
  const sleepRemainingSec = ref(0);

  const engine = computed<TtsEngineId>(() => settingsStore.state.data.ttsEngine || "local");
  const edgeVoice = computed<string>(
    () => settingsStore.state.data.ttsEdgeVoice || DEFAULT_EDGE_VOICES[0].id,
  );
  const customVoiceLabel = computed<string>(() => {
    const voice = settingsStore.state.data.ttsCustomVoice.trim();
    const model = settingsStore.state.data.ttsCustomModel.trim();
    if (voice && model) return `${voice} · ${model}`;
    return voice || model || "自定义接口";
  });

  let rawVoices: SpeechSynthesisVoice[] = [];
  let segments: HTMLElement[] = [];
  let highlightedEl: HTMLElement | null = null;
  let sessionId = 0;
  let sleepDeadlineMs = 0;
  let sleepTimerId: number | null = null;
  let currentAudio: HTMLAudioElement | null = null;
  let currentObjectUrl: string | null = null;
  let fallbackNotified = false;
  const prefetchMap = new Map<number, PrefetchEntry>();

  function clearPrefetch() {
    prefetchMap.clear();
  }

  function resetFallbackState() {
    fallbackToLocal.value = false;
    fallbackNotified = false;
  }

  function releaseAudio() {
    if (currentAudio) {
      currentAudio.onended = null;
      currentAudio.onerror = null;
      try {
        currentAudio.pause();
        currentAudio.removeAttribute("src");
        currentAudio.load();
      } catch {
        // 忽略释放阶段的媒体状态异常
      }
      currentAudio = null;
    }
    if (currentObjectUrl) {
      try {
        URL.revokeObjectURL(currentObjectUrl);
      } catch {
        // 忽略释放异常
      }
      currentObjectUrl = null;
    }
  }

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
    if (!isLocalSupported) return;
    const list = window.speechSynthesis.getVoices();
    rawVoices = list;
    const mapped: TtsVoiceOption[] = list.map((v) => ({
      voiceURI: v.voiceURI,
      name: v.name,
      lang: v.lang,
      isChinese: isPreferredSystemVoice(v.lang, v.name),
    }));
    mapped.sort((a, b) => {
      const rankDiff = systemVoiceRank(a.lang, a.name) - systemVoiceRank(b.lang, b.name);
      if (rankDiff !== 0) return rankDiff;
      return a.name.localeCompare(b.name, "zh-CN");
    });
    voices.value = mapped;

    if (mapped.length > 0 && !mapped.some((v) => v.voiceURI === selectedVoiceURI.value)) {
      selectedVoiceURI.value = mapped[0].voiceURI;
    }
  }

  async function syncEdgeVoiceCatalog() {
    try {
      const remote = await listEdgeVoices();
      if (Array.isArray(remote) && remote.length > 0) {
        edgeVoices.value = remote;
      }
    } catch {
      // 保留内置默认音色列表
    }
  }

  function collectSegments(): boolean {
    clearPrefetch();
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

  function findNextReadableIndex(fromIndex: number): number {
    for (let i = fromIndex; i < segments.length; i += 1) {
      if (getSegmentText(segments[i]).length > 0) {
        return i;
      }
    }
    return -1;
  }

  function activeSynthesisKey(targetEngine: "edge" | "custom"): string {
    const s = settingsStore.state.data;
    if (targetEngine === "edge") {
      return `edge|${edgeVoice.value}|${rate.value}`;
    }
    return `custom|${s.ttsCustomUrl}|${s.ttsCustomModel}|${s.ttsCustomVoice}|${rate.value}`;
  }

  function requestSynthesis(
    index: number,
    text: string,
    targetEngine: "edge" | "custom",
    key: string,
  ): Promise<TtsSynthesizeResult> {
    const cached = prefetchMap.get(index);
    if (cached && cached.key === key) {
      prefetchMap.delete(index);
      return cached.promise;
    }
    return synthesizeTts({
      text,
      rate: rate.value,
      engine: targetEngine,
      voice: targetEngine === "edge" ? edgeVoice.value : undefined,
    });
  }

  function scheduleNextPrefetch(currentIdx: number, targetEngine: "edge" | "custom", key: string) {
    const nextIdx = findNextReadableIndex(currentIdx + 1);
    if (nextIdx < 0) return;
    const existing = prefetchMap.get(nextIdx);
    if (existing && existing.key === key) return;
    // 仅保留下一句预取，避免连续跳段造成多余缓存
    for (const cachedIdx of Array.from(prefetchMap.keys())) {
      if (cachedIdx !== nextIdx) {
        prefetchMap.delete(cachedIdx);
      }
    }
    const nextText = getSegmentText(segments[nextIdx]);
    if (!nextText) return;
    const promise = synthesizeTts({
      text: nextText,
      rate: rate.value,
      engine: targetEngine,
      voice: targetEngine === "edge" ? edgeVoice.value : undefined,
    });
    // 防止尚未消费时触发未捕获的 Promise 拒绝，实际错误在轮到播放该句时处理降级
    promise.catch(() => {});
    prefetchMap.set(nextIdx, { key, promise });
  }

  function cancelSpeech() {
    sessionId += 1;
    releaseAudio();
    if (isLocalSupported) {
      window.speechSynthesis.cancel();
    }
  }

  function advanceAfterSegment(index: number, activeSession: number) {
    if (activeSession !== sessionId) return;
    if (index + 1 < segments.length) {
      speakSegment(index + 1);
    } else {
      void handleEndOfChapter();
    }
  }

  function speakSegmentLocal(index: number, text: string, activeSession: number) {
    if (!isLocalSupported) {
      isPlaying.value = false;
      isPaused.value = true;
      toastStore.error("当前环境不支持本地离线语音朗读");
      return;
    }
    if (rawVoices.length === 0) {
      refreshVoices();
    }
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
      advanceAfterSegment(index, activeSession);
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

  function fallbackToLocalSpeech(
    index: number,
    text: string,
    activeSession: number,
    failedEngine: "edge" | "custom",
    reason = "",
  ) {
    if (activeSession !== sessionId) return;
    releaseAudio();
    clearPrefetch();
    refreshVoices();
    const label = failedEngine === "edge" ? "微软在线语音" : "自定义语音服务";
    const suffix = reason ? `（${reason}）` : "";
    if (!isLocalSupported || voices.value.length === 0) {
      isPlaying.value = false;
      isPaused.value = true;
      toastStore.error(`${label}暂不可用${suffix}，且未检测到本地离线语音包`);
      return;
    }
    fallbackToLocal.value = true;
    if (!fallbackNotified) {
      fallbackNotified = true;
      toastStore.info(`${label}暂不可用${suffix}，已自动切换为本地离线语音继续朗读`);
    }
    speakSegmentLocal(index, text, activeSession);
  }

  async function speakSegmentRemote(
    index: number,
    text: string,
    activeSession: number,
    targetEngine: "edge" | "custom",
  ) {
    const key = activeSynthesisKey(targetEngine);
    const currentPromise = requestSynthesis(index, text, targetEngine, key);
    scheduleNextPrefetch(index, targetEngine, key);

    let result: TtsSynthesizeResult;
    try {
      result = await currentPromise;
    } catch (err) {
      fallbackToLocalSpeech(index, text, activeSession, targetEngine, summarizeTtsError(err));
      return;
    }
    if (activeSession !== sessionId) return;
    if (!result.audioBase64) {
      fallbackToLocalSpeech(index, text, activeSession, targetEngine, "未返回有效音频");
      return;
    }

    let objectUrl: string;
    try {
      const blob = base64ToBlob(result.audioBase64, result.mimeType);
      objectUrl = URL.createObjectURL(blob);
    } catch {
      fallbackToLocalSpeech(index, text, activeSession, targetEngine, "音频解码失败");
      return;
    }
    if (activeSession !== sessionId) {
      URL.revokeObjectURL(objectUrl);
      return;
    }

    releaseAudio();
    const audio = new Audio(objectUrl);
    currentAudio = audio;
    currentObjectUrl = objectUrl;

    audio.onended = () => {
      releaseAudio();
      advanceAfterSegment(index, activeSession);
    };
    audio.onerror = () => {
      fallbackToLocalSpeech(index, text, activeSession, targetEngine, "音频播放失败");
    };

    try {
      const playPromise = audio.play();
      if (playPromise && typeof playPromise.then === "function") {
        await playPromise;
      }
    } catch (err) {
      fallbackToLocalSpeech(
        index,
        text,
        activeSession,
        targetEngine,
        summarizeTtsError(err) || "音频播放失败",
      );
    }
  }

  function speakSegment(index: number) {
    const targetEngine = fallbackToLocal.value ? "local" : engine.value;
    if (targetEngine === "local" && !isLocalSupported) return;
    if (index < 0 || index >= segments.length) {
      void handleEndOfChapter();
      return;
    }

    const el = segments[index];
    const text = getSegmentText(el);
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

    if (targetEngine === "local") {
      speakSegmentLocal(index, text, activeSession);
    } else {
      void speakSegmentRemote(index, text, activeSession, targetEngine);
    }
  }

  async function handleEndOfChapter() {
    const activeSession = sessionId;
    clearHighlight();
    clearPrefetch();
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

  function ensureEngineReady(): boolean {
    if (engine.value !== "local") {
      return true;
    }
    if (!isLocalSupported) {
      toastStore.error("当前环境不支持离线语音朗读");
      return false;
    }
    refreshVoices();
    if (voices.value.length === 0) {
      toastStore.error("未检测到可用的 Windows 系统语音包，请先在系统设置中安装中文语音");
      return false;
    }
    return true;
  }

  function startFromCurrentView() {
    resetFallbackState();
    clearPrefetch();
    if (!ensureEngineReady()) return;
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
    if (!visible.value) return;
    if (!fallbackToLocal.value && engine.value === "local" && !isLocalSupported) return;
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

  /** 取消当前队列或媒体并保留段号续读，规避 WebView2 原生 pause/resume 卡死 */
  function togglePlayPause() {
    if (isPlaying.value) {
      cancelSpeech();
      clearPrefetch();
      isPlaying.value = false;
      isPaused.value = true;
      return;
    }
    if (!ensureEngineReady()) return;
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
    clearPrefetch();
    const target = Math.max(0, currentIndex.value - 1);
    speakSegment(target);
  }

  function nextSegment() {
    if (!visible.value || segments.length === 0) return;
    if (currentIndex.value + 1 < segments.length) {
      speakSegment(currentIndex.value + 1);
    } else {
      clearPrefetch();
      void handleEndOfChapter();
    }
  }

  function setRate(nextRate: number) {
    const clamped = Math.round(Math.min(2.0, Math.max(0.8, nextRate)) * 10) / 10;
    rate.value = clamped;
    clearPrefetch();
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
    if (isPlaying.value && (engine.value === "local" || fallbackToLocal.value)) {
      speakSegment(currentIndex.value);
    }
  }

  function setEngine(nextEngine: TtsEngineId) {
    if (engine.value === nextEngine && !fallbackToLocal.value) return;
    resetFallbackState();
    clearPrefetch();
    void settingsStore.patch({ ttsEngine: nextEngine });
    if (isPlaying.value) {
      if (nextEngine === "local" && !ensureEngineReady()) {
        cancelSpeech();
        isPlaying.value = false;
        isPaused.value = true;
        return;
      }
      speakSegment(currentIndex.value);
    }
  }

  function setEdgeVoice(nextVoice: string) {
    if (edgeVoice.value === nextVoice && !fallbackToLocal.value) return;
    resetFallbackState();
    clearPrefetch();
    void settingsStore.patch({ ttsEdgeVoice: nextVoice });
    if (isPlaying.value && engine.value === "edge") {
      speakSegment(currentIndex.value);
    }
  }

  function stop(hideBar = true) {
    cancelSpeech();
    clearPrefetch();
    clearHighlight();
    isPlaying.value = false;
    isPaused.value = false;
    currentIndex.value = 0;
    segments = [];
    totalSegments.value = 0;
    if (hideBar) {
      resetFallbackState();
      clearSleepTimer();
      visible.value = false;
    }
  }

  function handleBeforeUnload() {
    stop(false);
  }

  onMounted(() => {
    if (isLocalSupported) {
      refreshVoices();
      window.speechSynthesis.addEventListener("voiceschanged", refreshVoices);
    }
    void syncEdgeVoiceCatalog();
    window.addEventListener("beforeunload", handleBeforeUnload);
  });

  onBeforeUnmount(() => {
    stop(true);
    if (isLocalSupported) {
      window.speechSynthesis.removeEventListener("voiceschanged", refreshVoices);
    }
    window.removeEventListener("beforeunload", handleBeforeUnload);
  });

  return {
    visible,
    isPlaying,
    isPaused,
    engine,
    edgeVoice,
    edgeVoices,
    customVoiceLabel,
    fallbackToLocal,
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
    setEngine,
    setEdgeVoice,
    setSleepTimer,
    stop,
  };
}
