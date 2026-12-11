export type BookFormat = "txt" | "epub";
export type ReadingStatus = "unread" | "reading" | "finished";
export type BookStatusFilter = "all" | ReadingStatus;
export type ZhConvertMode = "none" | "t2s" | "s2t";
export type BookSortBy = "recent" | "added" | "title";
export type LibraryViewMode = "grid" | "list";

export interface BookQuery {
  status?: BookStatusFilter;
  tagId?: number | null;
  keyword?: string;
  sortBy?: BookSortBy;
}

export interface BookSummary {
  id: string;
  title: string;
  author: string;
  format: BookFormat;
  coverUrl: string | null;
  totalChars: number;
  totalChapters: number;
  readingStatus: ReadingStatus;
  isPinned: boolean;
  currentChapterIndex: number;
  readPercent: number;
  tagIds: number[];
  lastReadAt: number | null;
  addedAt: number;
  externalSourceKey: string | null;
}

export interface BookDetail {
  summary: BookSummary;
  description: string;
  sourcePath: string;
  sourceEncoding: string;
  fileSize: number;
  chapterRuleOverride: string | null;
  zhConvertOverride: ZhConvertMode | null;
  updatedAt: number;
}

export interface ImportItemResult {
  sourcePath: string;
  status: "imported" | "updated" | "up_to_date" | "duplicate" | "failed";
  book: BookSummary | null;
  error: string | null;
}

export interface BookMetaPatch {
  title?: string;
  author?: string;
  description?: string;
  readingStatus?: ReadingStatus;
  chapterRuleOverride?: string | null;
  zhConvertOverride?: ZhConvertMode | null;
}

export interface ReparseResult {
  book: BookDetail;
  usedSourceFile: boolean;
  notice: string | null;
}

export interface TagItem {
  id: number;
  name: string;
  sortOrder: number;
  bookCount: number;
}

export interface ChapterMeta {
  chapterIndex: number;
  title: string;
  level: number;
  charCount: number;
  fragment: string | null;
}

export interface ChapterContent {
  bookId: string;
  format: BookFormat;
  chapterIndex: number;
  title: string;
  totalChapters: number;
  charCount: number;
  paragraphs: string[] | null;
  html: string | null;
  anchorId: string | null;
}

export interface ResolvedEpubTarget {
  chapterIndex: number;
  fragment: string | null;
}
