import { invokeApi } from "./client";
import type {
  BookmarkItem,
  ChapterContent,
  ChapterMeta,
  CreateBookmarkPayload,
  ReadingProgress,
  ResolvedEpubTarget,
  SaveProgressPayload,
  SearchQuery,
  SearchResult,
  ZhConvertMode,
} from "@/types";

export function getChapters(
  bookId: string,
  zhConvert: ZhConvertMode | null = null,
): Promise<ChapterMeta[]> {
  return invokeApi<ChapterMeta[]>("get_chapters", { bookId, zhConvert });
}

export function getChapterContent(
  bookId: string,
  chapterIndex: number,
  zhConvert: ZhConvertMode | null = null,
): Promise<ChapterContent> {
  return invokeApi<ChapterContent>("get_chapter_content", {
    bookId,
    chapterIndex,
    zhConvert,
  });
}

export function resolveEpubHref(
  bookId: string,
  currentChapterIndex: number,
  targetHref: string,
): Promise<ResolvedEpubTarget | null> {
  return invokeApi<ResolvedEpubTarget | null>("resolve_epub_href", {
    bookId,
    currentChapterIndex,
    targetHref,
  });
}

export function getReadingProgress(bookId: string): Promise<ReadingProgress> {
  return invokeApi<ReadingProgress>("get_reading_progress", { bookId });
}

export function saveReadingProgress(payload: SaveProgressPayload): Promise<ReadingProgress> {
  return invokeApi<ReadingProgress>("save_reading_progress", { payload });
}

export function listBookmarks(bookId: string): Promise<BookmarkItem[]> {
  return invokeApi<BookmarkItem[]>("list_bookmarks", { bookId });
}

export function createBookmark(payload: CreateBookmarkPayload): Promise<BookmarkItem> {
  return invokeApi<BookmarkItem>("create_bookmark", { payload });
}

export function updateBookmarkNote(bookmarkId: number, note: string): Promise<BookmarkItem> {
  return invokeApi<BookmarkItem>("update_bookmark_note", { bookmarkId, note });
}

export function deleteBookmark(bookmarkId: number): Promise<void> {
  return invokeApi<void>("delete_bookmark", { bookmarkId });
}

export function searchBook(query: SearchQuery): Promise<SearchResult> {
  return invokeApi<SearchResult>("search_book", {
    query: {
      bookId: query.bookId,
      keyword: query.keyword,
      isRegex: query.isRegex ?? false,
      caseSensitive: query.caseSensitive ?? false,
      limit: query.limit ?? 200,
    },
  });
}

export function cancelBookSearch(): Promise<void> {
  return invokeApi<void>("cancel_book_search");
}
