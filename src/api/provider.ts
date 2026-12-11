import { invokeApi } from "./client";
import type {
  BookDetailPreview,
  DownloadJob,
  ProviderInfo,
  ProviderStatus,
  SearchBookItem,
  WatchScanSummary,
} from "@/types";

export function scanWatchFolder(): Promise<WatchScanSummary> {
  return invokeApi<WatchScanSummary>("scan_watch_folder");
}

export function listProviders(): Promise<ProviderInfo[]> {
  return invokeApi<ProviderInfo[]>("provider_list");
}

export function checkProviderStatus(providerId?: string): Promise<ProviderStatus> {
  return invokeApi<ProviderStatus>("provider_check_status", {
    providerId: providerId ?? null,
  });
}

export function searchProviderBooks(
  keyword: string,
  providerId?: string,
): Promise<SearchBookItem[]> {
  return invokeApi<SearchBookItem[]>("provider_search_books", {
    providerId: providerId ?? null,
    keyword,
  });
}

export function getProviderBookPreview(
  bookId: string,
  providerId?: string,
): Promise<BookDetailPreview> {
  return invokeApi<BookDetailPreview>("provider_get_book_preview", {
    providerId: providerId ?? null,
    bookId,
  });
}

export function startProviderDownload(params: {
  providerId?: string;
  bookId: string;
  titleHint?: string;
  authorHint?: string;
}): Promise<DownloadJob> {
  return invokeApi<DownloadJob>("provider_start_download", {
    providerId: params.providerId ?? null,
    bookId: params.bookId,
    titleHint: params.titleHint ?? null,
    authorHint: params.authorHint ?? null,
  });
}

export function cancelProviderDownload(jobId: string): Promise<void> {
  return invokeApi<void>("provider_cancel_download", { jobId });
}

export function listProviderJobs(providerId?: string): Promise<DownloadJob[]> {
  return invokeApi<DownloadJob[]>("provider_list_jobs", {
    providerId: providerId ?? null,
  });
}
