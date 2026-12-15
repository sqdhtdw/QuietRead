import { invokeApi } from "./client";
import type {
  BookDetail,
  BookMetaPatch,
  BookQuery,
  BookStatusCounts,
  BookSummary,
  ImportItemResult,
  ReadingStatus,
  ReparseResult,
  ShelfGroupItem,
} from "@/types";

export function importBooks(paths: string[]): Promise<ImportItemResult[]> {
  return invokeApi<ImportItemResult[]>("import_books", { paths });
}

export function importOrUpdateBook(params: {
  path: string;
  externalSourceKey?: string | null;
  matchBySourcePath?: boolean;
}): Promise<ImportItemResult> {
  return invokeApi<ImportItemResult>("import_or_update_book", {
    path: params.path,
    externalSourceKey: params.externalSourceKey ?? null,
    matchBySourcePath: params.matchBySourcePath ?? false,
  });
}

export function getBooks(query: BookQuery = {}): Promise<BookSummary[]> {
  return invokeApi<BookSummary[]>("get_books", {
    query: {
      status: query.status && query.status !== "all" ? query.status : null,
      tagId: query.tagId ?? null,
      keyword: query.keyword?.trim() || null,
      sortBy: query.sortBy ?? "recent",
      groupName: query.groupName?.trim() || null,
      ungroupedOnly: query.ungroupedOnly ?? false,
    },
  });
}

export function getBookStatusCounts(query: BookQuery = {}): Promise<BookStatusCounts> {
  return invokeApi<BookStatusCounts>("get_book_status_counts", {
    query: {
      status: null,
      tagId: query.tagId ?? null,
      keyword: query.keyword?.trim() || null,
      sortBy: null,
      groupName: query.groupName?.trim() || null,
      ungroupedOnly: query.ungroupedOnly ?? false,
    },
  });
}

export function listShelfGroups(): Promise<ShelfGroupItem[]> {
  return invokeApi<ShelfGroupItem[]>("list_shelf_groups");
}

export function createShelfGroup(name: string): Promise<string[]> {
  return invokeApi<string[]>("create_shelf_group", { name });
}

export function renameShelfGroup(oldName: string, newName: string): Promise<string[]> {
  return invokeApi<string[]>("rename_shelf_group", { oldName, newName });
}

export function reorderShelfGroups(groups: string[]): Promise<string[]> {
  return invokeApi<string[]>("reorder_shelf_groups", { groups });
}

export function deleteShelfGroup(name: string): Promise<string[]> {
  return invokeApi<string[]>("delete_shelf_group", { name });
}

export function setBooksGroup(bookIds: string[], groupName: string): Promise<number> {
  return invokeApi<number>("set_books_group", { bookIds, groupName });
}

export function batchUpdateBooksStatus(
  bookIds: string[],
  readingStatus: ReadingStatus,
): Promise<number> {
  return invokeApi<number>("batch_update_books_status", { bookIds, readingStatus });
}

export function batchDeleteBooks(
  bookIds: string[],
  deleteLocalCache: boolean,
): Promise<number> {
  return invokeApi<number>("batch_delete_books", { bookIds, deleteLocalCache });
}

export function setBookCover(bookId: string, imagePath: string): Promise<BookDetail> {
  return invokeApi<BookDetail>("set_book_cover", { bookId, imagePath });
}

export function clearBookCover(bookId: string): Promise<BookDetail> {
  return invokeApi<BookDetail>("clear_book_cover", { bookId });
}

export function getBookDetail(bookId: string): Promise<BookDetail> {
  return invokeApi<BookDetail>("get_book_detail", { bookId });
}

export function updateBookMeta(bookId: string, patch: BookMetaPatch): Promise<BookDetail> {
  return invokeApi<BookDetail>("update_book_meta", { bookId, patch });
}

export function toggleBookPin(bookId: string): Promise<boolean> {
  return invokeApi<boolean>("toggle_book_pin", { bookId });
}

export function deleteBook(bookId: string): Promise<void> {
  return invokeApi<void>("delete_book", { bookId });
}

export function reparseBook(bookId: string): Promise<ReparseResult> {
  return invokeApi<ReparseResult>("reparse_book", { bookId });
}

export function getPendingOpenFiles(): Promise<string[]> {
  return invokeApi<string[]>("get_pending_open_files");
}

export function revealBookInExplorer(bookId: string): Promise<void> {
  return invokeApi<void>("reveal_book_in_explorer", { bookId });
}
