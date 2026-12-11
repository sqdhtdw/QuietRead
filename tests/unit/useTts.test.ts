import { createApp, defineComponent } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { toastStore } from "@/stores/toast";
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
});
