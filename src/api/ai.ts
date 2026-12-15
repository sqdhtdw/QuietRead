import { invokeApi } from "./client";
import type {
  AiHistoryMessage,
  BookAiMessage,
  BookAiRecap,
  SaveBookAiRecapPayload,
} from "@/types";

export const AI_CONTEXT_CHAR_LIMIT = 12_000;
export const AI_HISTORY_LIMIT = 12;

export interface AiPresetOption {
  label: string;
  baseUrl: string;
  model: string;
}

export const AI_PROVIDER_PRESETS: AiPresetOption[] = [
  { label: "DeepSeek", baseUrl: "https://api.deepseek.com/v1", model: "deepseek-chat" },
  { label: "OpenAI", baseUrl: "https://api.openai.com/v1", model: "gpt-4o-mini" },
  { label: "Ollama 本地", baseUrl: "http://127.0.0.1:11434/v1", model: "qwen2.5:7b" },
];

export function isLoopbackAiUrl(raw: string): boolean {
  try {
    const parsed = new URL(raw.trim());
    const host = parsed.hostname.toLowerCase();
    return host === "localhost" || host === "127.0.0.1" || host === "::1" || host === "[::1]";
  } catch {
    return false;
  }
}

export function isAiConfigured(params: {
  aiBaseUrl: string;
  aiApiKey: string;
  aiModel: string;
}): { ready: boolean; reason: string } {
  const baseUrl = params.aiBaseUrl.trim();
  const model = params.aiModel.trim();
  const apiKey = params.aiApiKey.trim();
  if (!baseUrl) {
    return { ready: false, reason: "尚未填写接口地址（Base URL）。" };
  }
  if (!baseUrl.startsWith("http://") && !baseUrl.startsWith("https://")) {
    return { ready: false, reason: "接口地址需以 http:// 或 https:// 开头。" };
  }
  if (!model) {
    return { ready: false, reason: "尚未填写模型名称（Model）。" };
  }
  if (!isLoopbackAiUrl(baseUrl) && !apiKey) {
    return { ready: false, reason: "远程接口需填写 API Key（本地回环地址可留空）。" };
  }
  return { ready: true, reason: "" };
}

export function listBookAiMessages(bookId: string) {
  return invokeApi<BookAiMessage[]>("list_book_ai_messages", { bookId });
}

export function clearBookAiMessages(bookId: string) {
  return invokeApi<number>("clear_book_ai_messages", { bookId });
}

export function startAiChatStream(params: {
  requestId: string;
  bookId: string;
  chapterIndex: number;
  quoteText: string;
  userPrompt: string;
  contextText: string;
  historyMessages: AiHistoryMessage[];
}) {
  return invokeApi<BookAiMessage>("ai_chat_stream", {
    requestId: params.requestId,
    bookId: params.bookId,
    chapterIndex: params.chapterIndex,
    quoteText: params.quoteText,
    userPrompt: params.userPrompt,
    contextText: params.contextText,
    historyMessages: params.historyMessages,
  });
}

export function cancelAiChatStream(requestId: string) {
  return invokeApi<boolean>("ai_cancel_stream", { requestId });
}

export function testAiConnection() {
  return invokeApi<string>("test_ai_connection");
}

export function getBookAiRecap(bookId: string) {
  return invokeApi<BookAiRecap | null>("get_book_ai_recap", { bookId });
}

export function saveBookAiRecap(payload: SaveBookAiRecapPayload) {
  return invokeApi<BookAiRecap>("save_book_ai_recap", { payload });
}

export function generateBookAiRecap(params: {
  requestId: string;
  bookId: string;
  currentChapterIndex: number;
}) {
  return invokeApi<BookAiRecap>("generate_book_ai_recap", {
    requestId: params.requestId,
    bookId: params.bookId,
    currentChapterIndex: params.currentChapterIndex,
  });
}
