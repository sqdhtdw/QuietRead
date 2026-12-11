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
