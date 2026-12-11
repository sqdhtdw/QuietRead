export interface ReadingProgress {
  bookId: string;
  chapterIndex: number;
  scrollRatio: number;
  readPercent: number;
  anchorSnippet: string;
  updatedAt: number;
}

export interface SaveProgressPayload {
  bookId: string;
  chapterIndex: number;
  scrollRatio: number;
  anchorSnippet: string;
}

export interface BookmarkItem {
  id: number;
  bookId: string;
  chapterIndex: number;
  chapterTitle: string;
  scrollRatio: number;
  excerpt: string;
  note: string;
  createdAt: number;
}

export interface CreateBookmarkPayload {
  bookId: string;
  chapterIndex: number;
  scrollRatio: number;
  excerpt: string;
  note?: string | null;
}

export interface DailyReadingStat {
  date: string;
  durationSeconds: number;
  chaptersRead: number;
}

export interface ReadingStatsSummary {
  todaySeconds: number;
  totalSeconds: number;
  currentStreakDays: number;
  finishedBooksCount: number;
  last14Days: DailyReadingStat[];
}

export type HighlightColor = "amber" | "sage" | "rose";

export interface BookHighlight {
  id: string;
  bookId: string;
  chapterIndex: number;
  quoteText: string;
  prefixContext: string;
  suffixContext: string;
  color: HighlightColor;
  note: string;
  createdAt: number;
  updatedAt: number;
}

export interface CreateHighlightPayload {
  bookId: string;
  chapterIndex: number;
  quoteText: string;
  prefixContext: string;
  suffixContext: string;
  color: HighlightColor;
  note?: string | null;
}

export interface DailyReadingStat {
  date: string;
  durationSeconds: number;
  chaptersRead: number;
}

export interface ReadingStatsSummary {
  todaySeconds: number;
  totalSeconds: number;
  currentStreakDays: number;
  finishedBooksCount: number;
  last14Days: DailyReadingStat[];
}

export interface SearchQuery {
  bookId: string;
  keyword: string;
  isRegex?: boolean;
  caseSensitive?: boolean;
  limit?: number;
}

export interface SearchMatch {
  chapterIndex: number;
  chapterTitle: string;
  matchIndexInChapter: number;
  snippet: string;
  /** Unicode 标量值起始索引，切分必须使用 Array.from(snippet) */
  highlightStart: number;
  /** Unicode 标量值结束索引（不含） */
  highlightEnd: number;
}

export interface SearchResult {
  bookId: string;
  keyword: string;
  matches: SearchMatch[];
  truncated: boolean;
  cancelled: boolean;
  elapsedMs: number;
}
