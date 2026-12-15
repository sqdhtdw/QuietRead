export type AiMessageRole = "user" | "assistant";

export interface BookAiMessage {
  id: string;
  bookId: string;
  chapterIndex: number;
  role: AiMessageRole;
  content: string;
  quoteText: string;
  createdAt: number;
}

export interface AiHistoryMessage {
  role: AiMessageRole;
  content: string;
}

export interface AiStreamChunkEvent {
  requestId: string;
  bookId: string;
  delta: string;
}

export interface AiStreamDoneEvent {
  requestId: string;
  bookId: string;
  canceled: boolean;
  message: BookAiMessage | null;
}

export interface AiStreamErrorEvent {
  requestId: string;
  bookId: string;
  message: string;
  partialMessage: BookAiMessage | null;
}

export interface BookAiCharacter {
  name: string;
  role: string;
  relations: string;
  status: string;
}

export interface BookAiRecap {
  bookId: string;
  upToChapterIndex: number;
  summaryText: string;
  charactersJson: string;
  updatedAt: number;
}

export interface SaveBookAiRecapPayload {
  bookId: string;
  upToChapterIndex: number;
  summaryText: string;
  charactersJson: string;
}

export const DEFAULT_AI_SYSTEM_PROMPT =
  "你是 QuietRead 的安静阅读助手。请严格依据用户提供的正文或引用片段客观回答，不捏造未出现的情节，不剧透后续内容。表达克制简洁、条理清晰；如所给片段信息不足，请直接说明。";
