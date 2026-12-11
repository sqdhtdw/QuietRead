import { invokeApi } from "./client";
import type { TtsEngineId } from "@/types";

export interface EdgeVoiceInfo {
  id: string;
  label: string;
  lang: string;
}

export interface TtsSynthesizeResult {
  mimeType: string;
  audioBase64: string;
}

export const DEFAULT_EDGE_VOICES: EdgeVoiceInfo[] = [
  { id: "zh-CN-XiaoxiaoNeural", label: "晓晓（女 · 温暖自然）", lang: "zh-CN" },
  { id: "zh-CN-YunxiNeural", label: "云希（男 · 阳光叙事）", lang: "zh-CN" },
  { id: "zh-CN-YunjianNeural", label: "云健（男 · 沉稳有声）", lang: "zh-CN" },
  { id: "zh-CN-XiaoyiNeural", label: "晓伊（女 · 柔和生动）", lang: "zh-CN" },
  { id: "zh-CN-YunyangNeural", label: "云扬（男 · 新闻播报）", lang: "zh-CN" },
  { id: "zh-CN-XiaochenNeural", label: "晓辰（女 · 自然闲谈）", lang: "zh-CN" },
  { id: "zh-CN-XiaohanNeural", label: "晓涵（女 · 知性温润）", lang: "zh-CN" },
  { id: "zh-CN-XiaomengNeural", label: "晓梦（女 · 轻快清甜）", lang: "zh-CN" },
  { id: "zh-HK-HiuGaaiNeural", label: "晓佳（女 · 粤语）", lang: "zh-HK" },
  { id: "zh-HK-WanLungNeural", label: "云龙（男 · 粤语）", lang: "zh-HK" },
  { id: "zh-TW-HsiaoChenNeural", label: "晓臻（女 · 台湾国语）", lang: "zh-TW" },
  { id: "zh-TW-YunJheNeural", label: "云哲（男 · 台湾国语）", lang: "zh-TW" },
  { id: "en-US-AvaMultilingualNeural", label: "Ava Multilingual（女 · 多语）", lang: "en-US" },
  { id: "en-US-AndrewMultilingualNeural", label: "Andrew Multilingual（男 · 多语）", lang: "en-US" },
];

export function listEdgeVoices() {
  return invokeApi<EdgeVoiceInfo[]>("tts_list_edge_voices");
}

export function synthesizeTts(params: {
  text: string;
  rate: number;
  engine?: TtsEngineId;
  voice?: string;
}) {
  return invokeApi<TtsSynthesizeResult>("tts_synthesize", {
    text: params.text,
    rate: params.rate,
    engine: params.engine,
    voice: params.voice,
  });
}
