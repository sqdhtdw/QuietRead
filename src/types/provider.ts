export type TomatoBridgeMode = "managed" | "external";
export type TomatoOutputFormat = "epub" | "txt";

export interface ProviderInfo {
  id: string;
  name: string;
}

export interface ProviderStatus {
  providerId: string;
  mode: TomatoBridgeMode | "opds";
  configured: boolean;
  connected: boolean;
  version: string | null;
  locked: boolean;
  prewarmInProgress: boolean;
  prewarmError: string | null;
  message: string;
  endpoint: string | null;
}

export interface SearchBookItem {
  providerId: string;
  bookId: string;
  externalSourceKey: string;
  title: string;
  author: string;
  statusText: string | null;
  wordCountText: string | null;
  category: string | null;
  summary: string | null;
}

export interface BookDetailPreview {
  providerId: string;
  bookId: string;
  externalSourceKey: string;
  title: string;
  originalTitle: string | null;
  author: string;
  description: string;
  tags: string[];
  coverDataUrl: string | null;
  finished: boolean | null;
  chapterCount: number;
  wordCount: number | null;
  score: number | null;
  readCountText: string | null;
  category: string | null;
  firstChapterTitle: string | null;
  lastChapterTitle: string | null;
}

export type DownloadJobState =
  | "queued"
  | "running"
  | "importing"
  | "done"
  | "failed"
  | "canceled";

export interface DownloadJob {
  jobId: string;
  remoteJobId: string | null;
  providerId: string;
  bookId: string;
  externalSourceKey: string;
  title: string;
  author: string;
  state: DownloadJobState;
  savedChapters: number;
  chapterTotal: number;
  percent: number;
  message: string | null;
  importedBookId: string | null;
  importStatus: string | null;
  createdAt: number;
  updatedAt: number;
}

export interface WatchScanSummary {
  scanned: number;
  imported: number;
  updated: number;
  skipped: number;
  failed: number;
}
