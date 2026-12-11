import { invokeApi } from "./client";
import type {
  BookDetail,
  BookMetaPatch,
  BookQuery,
  BookSummary,
  ImportItemResult,
  ReparseResult,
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
    },
  });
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
