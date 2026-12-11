import { createApp, defineComponent } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { toastStore } from "@/stores/toast";
import { settingsStore } from "@/stores/settings";
import * as ttsApi from "@/api/tts";
import { useTts } from "@/composables/useTts";

class FakeUtterance {
  text: string;
  rate = 1;
  lang = "zh-CN";
  voice: SpeechSynthesisVoice | null = null;
  onend: (() => void) | null = null;
  onerror: ((ev: { error: string }) => void) | null = null;

  constructor(text: string) {
    this.text = text;
  }
}

describe("useTts 睡眠定时", () => {
  let spoken: FakeUtterance[] = [];
  let cancelMock: ReturnType<typeof vi.fn>;
  let container: HTMLElement;

  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-12-11T22:00:00.000Z"));
    spoken = [];
    cancelMock = vi.fn();

    container = document.createElement("main");
    const article = document.createElement("article");
    article.className = "reader-article";
    const p1 = document.createElement("p");
    p1.className = "txt-paragraph";
    p1.textContent = "第一段测试朗读内容。";
    p1.scrollIntoView = vi.fn();
    p1.getBoundingClientRect = () => new DOMRect(0, 40, 600, 30);
    article.appendChild(p1);
    container.appendChild(article);
    container.getBoundingClientRect = () => new DOMRect(0, 0, 800, 600);
    document.body.appendChild(container);

    vi.stubGlobal("SpeechSynthesisUtterance", FakeUtterance);
    Object.defineProperty(window, "speechSynthesis", {
      value: {
        getVoices: () => [{ voiceURI: "zh-voice", name: "Microsoft Xiaoxiao", lang: "zh-CN" }],
        speak: (u: FakeUtterance) => {
          spoken.push(u);
        },
        cancel: cancelMock,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      },
      configurable: true,
    });
    toastStore.items.splice(0, toastStore.items.length);
    settingsStore.state.data.ttsEngine = "local";
    settingsStore.state.data.ttsEdgeVoice = "zh-CN-XiaoxiaoNeural";
    vi.spyOn(ttsApi, "listEdgeVoices").mockResolvedValue(ttsApi.DEFAULT_EDGE_VOICES);
  });

  afterEach(() => {
    container.remove();
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  function mountTts(onChapterEnded: () => Promise<boolean>) {
    let api!: ReturnType<typeof useTts>;
    const host = document.createElement("div");
    const app = createApp(
      defineComponent({
        setup() {
          api = useTts({
            getContainer: () => container,
            onChapterEnded,
          });
          return () => null;
        },
      }),
    );
    app.mount(host);
    return { api, unmount: () => app.unmount() };
  }

  it("15 分钟睡眠定时归零后停止朗读、重置状态并弹出提示", async () => {
    const onChapterEnded = vi.fn(async () => true);
    const { api, unmount } = mountTts(onChapterEnded);

    api.togglePanel();
    expect(api.isPlaying.value).toBe(true);

    api.setSleepTimer("15");
    expect(api.sleepMode.value).toBe("15");
    expect(api.sleepRemainingSec.value).toBe(900);

    await vi.advanceTimersByTimeAsync(15 * 60_000);
    expect(api.isPlaying.value).toBe(false);
    expect(api.sleepMode.value).toBe("off");
    expect(api.sleepRemainingSec.value).toBe(0);
    expect(cancelMock).toHaveBeenCalled();
    expect(toastStore.items.some((item) => item.text.includes("睡眠定时已到"))).toBe(true);
    unmount();
  });

  it("读完本章停止模式在章末拦截切章并重置定时", async () => {
    const onChapterEnded = vi.fn(async () => true);
    const { api, unmount } = mountTts(onChapterEnded);

    api.togglePanel();
    api.setSleepTimer("chapter");
    expect(spoken.length).toBe(1);

    // 触发最后一段朗读结束
    spoken[0].onend?.();
    await Promise.resolve();

    expect(onChapterEnded).not.toHaveBeenCalled();
    expect(api.isPlaying.value).toBe(false);
    expect(api.sleepMode.value).toBe("off");
    expect(toastStore.items.some((item) => item.text.includes("本章朗读完毕"))).toBe(true);

    // 再次开启定时并关闭听书栏，确认清理定时
    api.setSleepTimer("30");
    api.stop(true);
    expect(api.sleepMode.value).toBe("off");
    expect(api.sleepRemainingSec.value).toBe(0);
    unmount();
  });

  it("本地模式完整保留繁粤中文与 Multilingual 系统音色并优先排序", () => {
    Object.defineProperty(window, "speechSynthesis", {
      value: {
        getVoices: () => [
          { voiceURI: "fr", name: "Microsoft Denise", lang: "fr-FR" },
          { voiceURI: "multi", name: "Microsoft AvaMultilingual Online", lang: "en-US" },
          { voiceURI: "hk", name: "Microsoft HiuGaai", lang: "zh-HK" },
          { voiceURI: "tw", name: "Microsoft HsiaoChen", lang: "zh-TW" },
          { voiceURI: "cn", name: "Microsoft Xiaoxiao", lang: "zh-CN" },
        ],
        speak: vi.fn(),
        cancel: cancelMock,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      },
      configurable: true,
    });

    const { api, unmount } = mountTts(async () => false);
    expect(api.voices.value.map((v) => v.voiceURI)).toEqual(["cn", "tw", "hk", "multi", "fr"]);
    expect(api.voices.value.slice(0, 4).every((v) => v.isChinese)).toBe(true);
    expect(api.voices.value[4].isChinese).toBe(false);
    unmount();
  });

  it("在线引擎并发预取下一段并在接口异常时单次提示降级本地语音", async () => {
    const article = container.querySelector(".reader-article")!;
    const p2 = document.createElement("p");
    p2.className = "txt-paragraph";
    p2.textContent = "第二段预取测试文本。";
    p2.scrollIntoView = vi.fn();
    p2.getBoundingClientRect = () => new DOMRect(0, 80, 600, 30);
    article.appendChild(p2);

    const synthSpy = vi
      .spyOn(ttsApi, "synthesizeTts")
      .mockRejectedValue(new Error("network offline"));
    settingsStore.state.data.ttsEngine = "edge";

    const { api, unmount } = mountTts(async () => false);
    api.togglePanel();

    // 播放第 0 段时应同时发起第 1 段预取
    expect(synthSpy).toHaveBeenCalledTimes(2);
    expect(synthSpy.mock.calls[0][0].text).toBe("第一段测试朗读内容。");
    expect(synthSpy.mock.calls[1][0].text).toBe("第二段预取测试文本。");

    await Promise.resolve();
    await Promise.resolve();

    expect(api.fallbackToLocal.value).toBe(true);
    expect(spoken.length).toBe(1);
    expect(spoken[0].text).toBe("第一段测试朗读内容。");
    const fallbackToast = toastStore.items.find((item) =>
      item.text.includes("自动切换为本地离线语音"),
    );
    expect(fallbackToast?.text).toContain("网络连接异常");
    expect(toastStore.items.filter((item) => item.text.includes("自动切换为本地离线语音")).length).toBe(1);

    // 切入下一段继续沿用本地离线语音，不重复触发网络请求或重复提示
    spoken[0].onend?.();
    expect(synthSpy).toHaveBeenCalledTimes(2);
    expect(spoken.length).toBe(2);
    expect(toastStore.items.filter((item) => item.text.includes("自动切换为本地离线语音")).length).toBe(1);
    unmount();
  });
});
