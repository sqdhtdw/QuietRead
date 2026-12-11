import { computed, reactive } from "vue";
import { formatApiError } from "@/api/client";
import {
  cancelProviderDownload,
  checkProviderStatus,
  getProviderBookPreview,
  listProviderJobs,
  listProviders,
  searchProviderBooks,
  startProviderDownload,
} from "@/api/provider";
import type {
  BookDetailPreview,
  BookSummary,
  DownloadJob,
  ProviderInfo,
  ProviderStatus,
  SearchBookItem,
} from "@/types";
import { toastStore } from "./toast";

const DEFAULT_PROVIDER_ID = "tomato";

const state = reactive<{
  providers: ProviderInfo[];
  selectedProviderId: string;
  status: ProviderStatus | null;
  checkingStatus: boolean;
  keyword: string;
  searching: boolean;
  searchedOnce: boolean;
  searchError: string | null;
  results: SearchBookItem[];
  previews: Record<string, BookDetailPreview>;
  previewLoadingKey: string | null;
  previewError: Record<string, string>;
  jobs: DownloadJob[];
}>({
  providers: [
    { id: DEFAULT_PROVIDER_ID, name: "番茄下载器" },
    { id: "opds", name: "OPDS 书库" },
  ],
  selectedProviderId: DEFAULT_PROVIDER_ID,
  status: null,
  checkingStatus: false,
  keyword: "",
  searching: false,
  searchedOnce: false,
  searchError: null,
  results: [],
  previews: {},
  previewLoadingKey: null,
  previewError: {},
  jobs: [],
});

const activeJobCount = computed(
  () =>
    state.jobs.filter(
      (j) => j.state === "queued" || j.state === "running" || j.state === "importing",
    ).length,
);

function findActiveJobBySourceKey(externalSourceKey: string): DownloadJob | undefined {
  return state.jobs.find(
    (j) =>
      j.externalSourceKey === externalSourceKey &&
      (j.state === "queued" || j.state === "running" || j.state === "importing"),
  );
}

function upsertJob(job: DownloadJob) {
  const idx = state.jobs.findIndex((item) => item.jobId === job.jobId);
  if (idx >= 0) {
    state.jobs.splice(idx, 1, job);
  } else {
    state.jobs.unshift(job);
  }
  state.jobs.sort((a, b) => b.createdAt - a.createdAt || b.jobId.localeCompare(a.jobId));
}

async function initProviders() {
  try {
    const list = await listProviders();
    if (list.length > 0) {
      state.providers = list;
      if (!list.some((p) => p.id === state.selectedProviderId)) {
        state.selectedProviderId = list[0].id;
      }
    }
  } catch {
    // 保留默认本地列表
  }
}

async function refreshJobs() {
  try {
    state.jobs = await listProviderJobs();
  } catch {
    // 忽略非 Tauri 环境异常
  }
}

let statusSeq = 0;
let searchSeq = 0;

async function refreshStatus(providerId = state.selectedProviderId): Promise<ProviderStatus | null> {
  const isCurrent = providerId === state.selectedProviderId;
  const seq = ++statusSeq;
  if (isCurrent) {
    state.checkingStatus = true;
  }
  try {
    const res = await checkProviderStatus(providerId);
    if (seq === statusSeq && state.selectedProviderId === providerId) {
      state.status = res;
    }
    return res;
  } catch (err) {
    const fallback: ProviderStatus = {
      providerId,
      mode: providerId === "opds" ? "opds" : "managed",
      configured: false,
      connected: false,
      version: null,
      locked: false,
      prewarmInProgress: false,
      prewarmError: null,
      message: formatApiError(err, providerId === "opds" ? "检测 OPDS 书库状态失败" : "检测下载器状态失败"),
      endpoint: null,
    };
    if (seq === statusSeq && state.selectedProviderId === providerId) {
      state.status = fallback;
    }
    return fallback;
  } finally {
    if (seq === statusSeq && state.selectedProviderId === providerId) {
      state.checkingStatus = false;
    }
  }
}

async function search(rawKeyword?: string) {
  const kw = (rawKeyword ?? state.keyword).trim();
  const targetProvider = state.selectedProviderId;
  state.keyword = kw;
  if (!kw) {
    state.results = [];
    state.searchedOnce = false;
    state.searchError = null;
    return;
  }

  const seq = ++searchSeq;
  state.searching = true;
  state.searchError = null;
  try {
    const list = await searchProviderBooks(kw, targetProvider);
    if (seq !== searchSeq || state.selectedProviderId !== targetProvider) return;
    state.results = list;
    state.searchedOnce = true;
    if (state.status && state.status.providerId === targetProvider && !state.status.connected) {
      state.status = { ...state.status, configured: true, connected: true };
    }
  } catch (err) {
    if (seq !== searchSeq || state.selectedProviderId !== targetProvider) return;
    state.results = [];
    state.searchedOnce = true;
    state.searchError = formatApiError(err, "搜索失败，请稍后重试");
  } finally {
    if (seq === searchSeq && state.selectedProviderId === targetProvider) {
      state.searching = false;
    }
  }
}

async function loadPreview(item: SearchBookItem) {
  const key = item.externalSourceKey;
  if (state.previews[key] || state.previewLoadingKey === key) return;
  state.previewLoadingKey = key;
  delete state.previewError[key];
  try {
    state.previews[key] = await getProviderBookPreview(item.bookId, item.providerId);
  } catch (err) {
    state.previewError[key] = formatApiError(err, "加载书籍详情失败");
  } finally {
    if (state.previewLoadingKey === key) {
      state.previewLoadingKey = null;
    }
  }
}

async function enqueue(params: {
  providerId: string;
  bookId: string;
  title?: string;
  author?: string;
  isUpdate?: boolean;
}): Promise<DownloadJob | null> {
  try {
    const job = await startProviderDownload({
      providerId: params.providerId,
      bookId: params.bookId,
      titleHint: params.title,
      authorHint: params.author,
    });
    upsertJob(job);
    const label = params.title || job.title;
    if (params.isUpdate) {
      toastStore.info(`已加入连载更新队列：《${label}》`);
    } else if (activeJobCount.value > 1) {
      toastStore.info(`已加入下载队列（排队中）：《${label}》`);
    } else {
      toastStore.info(`开始下载：《${label}》`);
    }
    return job;
  } catch (err) {
    toastStore.error(formatApiError(err, "发起下载任务失败"));
    return null;
  }
}

async function updateSerialBook(book: BookSummary): Promise<DownloadJob | null> {
  const rawKey = book.externalSourceKey?.trim();
  if (!rawKey) return null;
  const sepIdx = rawKey.indexOf(":");
  if (sepIdx <= 0 || sepIdx === rawKey.length - 1) {
    toastStore.error("该书籍的外部来源标识格式无效");
    return null;
  }
  const providerId = rawKey.slice(0, sepIdx);
  const bookId = rawKey.slice(sepIdx + 1);
  return enqueue({
    providerId,
    bookId,
    title: book.title,
    author: book.author,
    isUpdate: true,
  });
}

async function cancelJob(jobId: string) {
  try {
    await cancelProviderDownload(jobId);
  } catch (err) {
    toastStore.error(formatApiError(err, "取消任务失败"));
  }
}

async function retryJob(job: DownloadJob) {
  await enqueue({
    providerId: job.providerId,
    bookId: job.bookId,
    title: job.title,
    author: job.author,
  });
}

function handleJobEvent(job: DownloadJob) {
  const prev = state.jobs.find((item) => item.jobId === job.jobId);
  upsertJob(job);
  if (prev?.state !== job.state) {
    if (job.state === "done" && job.importStatus === "up_to_date") {
      toastStore.info(`《${job.title}》已是最新，无需更新`);
    } else if (job.state === "done" && job.importStatus === "duplicate") {
      toastStore.info(`《${job.title}》与书架中已有书籍内容一致`);
    } else if (job.state === "failed" && job.message) {
      toastStore.error(`《${job.title}》下载失败：${job.message}`, 4200);
    }
  }
}

export const providerStore = {
  state,
  activeJobCount,
  findActiveJobBySourceKey,
  initProviders,
  refreshJobs,
  refreshStatus,
  search,
  loadPreview,
  enqueue,
  updateSerialBook,
  cancelJob,
  retryJob,
  handleJobEvent,
};
