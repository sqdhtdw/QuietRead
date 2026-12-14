import { reactive } from "vue";
import { getBookDetail } from "@/api/books";
import { formatApiError } from "@/api/client";
import {
  cancelBookSearch,
  createBookHighlight,
  createBookmark,
  deleteBookHighlight,
  deleteBookmark,
  getChapterContent,
  getChapters,
  getReadingProgress,
  listBookHighlights,
  listBookmarks,
  resolveEpubHref,
  saveReadingProgress,
  updateBookHighlight,
  updateBookmarkNote,
} from "@/api/reader";
import type {
  BookDetail,
  BookHighlight,
  BookmarkItem,
  ChapterContent,
  ChapterMeta,
  HighlightColor,
  ReadingProgress,
  WebDavProgressUpdate,
  ZhConvertMode,
} from "@/types";
import { settingsStore } from "./settings";
import { toastStore } from "./toast";

export type ReaderDrawer = "toc" | "search" | "appearance" | "bookmark" | "purify" | "ai" | null;

export interface RestoreRequest {
  token: number;
  anchorId: string | null;
  anchorSnippet: string;
  highlightId?: string | null;
  scrollRatio: number;
}

interface PrefetchedChapter {
  bookId: string;
  chapterIndex: number;
  zhMode: ZhConvertMode;
  content: ChapterContent;
}

const state = reactive<{
  book: BookDetail | null;
  chapters: ChapterMeta[];
  chapter: ChapterContent | null;
  chapterRenderSeq: number;
  bookmarks: BookmarkItem[];
  highlights: BookHighlight[];
  chapterIndex: number;
  scrollRatio: number;
  readPercent: number;
  loading: boolean;
  chapterLoading: boolean;
  error: string | null;
  activeDrawer: ReaderDrawer;
  lightboxSrc: string | null;
  restoreRequest: RestoreRequest | null;
}>({
  book: null,
  chapters: [],
  chapter: null,
  chapterRenderSeq: 0,
  bookmarks: [],
  highlights: [],
  chapterIndex: 0,
  scrollRatio: 0,
  readPercent: 0,
  loading: false,
  chapterLoading: false,
  error: null,
  activeDrawer: null,
  lightboxSrc: null,
  restoreRequest: null,
});

/** 仅缓存相邻下一章（最多 1 章），避免占用额外内存 */
let prefetchedNext: PrefetchedChapter | null = null;
let loadSeq = 0;
let prefetchSeq = 0;
let restoreToken = 0;

function effectiveZhMode(): ZhConvertMode {
  return state.book?.zhConvertOverride ?? settingsStore.state.data.zhConvert;
}

function clearPrefetch() {
  prefetchedNext = null;
  prefetchSeq += 1;
}

function computeReadPercent(chapterIndex: number, scrollRatio: number, totalChapters: number): number {
  if (totalChapters <= 0) return 0;
  return Math.min(1, Math.max(0, (chapterIndex + Math.min(1, Math.max(0, scrollRatio))) / totalChapters));
}

function schedulePrefetchNext(bookId: string, currentIndex: number, totalChapters: number) {
  const nextIndex = currentIndex + 1;
  clearPrefetch();
  if (nextIndex >= totalChapters) return;
  const zhMode = effectiveZhMode();
  const seq = ++prefetchSeq;
  void getChapterContent(bookId, nextIndex, zhMode)
    .then((content) => {
      if (seq === prefetchSeq && state.book?.summary.id === bookId) {
        prefetchedNext = { bookId, chapterIndex: nextIndex, zhMode, content };
      }
    })
    .catch(() => {
      // 后台预加载失败静默忽略，真正切章时再走主加载与错误提示
    });
}

async function openBook(bookId: string): Promise<boolean> {
  const seq = ++loadSeq;
  clearPrefetch();
  state.loading = true;
  state.error = null;
  state.activeDrawer = null;
  state.lightboxSrc = null;

  try {
    const [detail, progress] = await Promise.all([
      getBookDetail(bookId),
      getReadingProgress(bookId),
    ]);
    if (seq !== loadSeq) return false;

    state.book = detail;
    const zhMode = detail.zhConvertOverride ?? settingsStore.state.data.zhConvert;
    const total = detail.summary.totalChapters;
    const targetIdx = total > 0 ? Math.min(Math.max(0, progress.chapterIndex), total - 1) : 0;

    const [chapters, content, bookmarks, highlights] = await Promise.all([
      getChapters(bookId, zhMode),
      total > 0 ? getChapterContent(bookId, targetIdx, zhMode) : Promise.resolve(null),
      listBookmarks(bookId),
      listBookHighlights(bookId),
    ]);
    if (seq !== loadSeq) return false;

    state.chapters = chapters;
    state.chapter = content;
    state.chapterRenderSeq += 1;
    state.bookmarks = bookmarks;
    state.highlights = highlights;
    state.chapterIndex = targetIdx;
    state.scrollRatio = progress.scrollRatio;
    state.readPercent =
      progress.updatedAt > 0
        ? progress.readPercent
        : computeReadPercent(targetIdx, progress.scrollRatio, total);
    state.restoreRequest = {
      token: ++restoreToken,
      anchorId: progress.updatedAt > 0 ? null : (content?.anchorId ?? null),
      anchorSnippet: progress.anchorSnippet,
      scrollRatio: progress.scrollRatio,
    };

    void settingsStore.patch({ lastBookId: bookId }, true);
    schedulePrefetchNext(bookId, targetIdx, total);
    return true;
  } catch (err) {
    if (seq === loadSeq) {
      const msg = formatApiError(err, "打开书籍失败");
      state.error = msg;
      toastStore.error(msg);
    }
    return false;
  } finally {
    if (seq === loadSeq) {
      state.loading = false;
    }
  }
}

async function goToChapter(
  chapterIndex: number,
  options?: {
    scrollRatio?: number;
    anchorSnippet?: string;
    anchorId?: string | null;
    highlightId?: string | null;
  },
) {
  const book = state.book;
  if (!book) return;
  const total = book.summary.totalChapters;
  if (total <= 0) return;
  const targetIdx = Math.min(Math.max(0, chapterIndex), total - 1);
  const bookId = book.summary.id;
  const zhMode = effectiveZhMode();
  const targetRatio = options?.scrollRatio ?? 0;
  const targetSnippet = options?.anchorSnippet ?? "";
  const targetHighlightId = options?.highlightId ?? null;

  // 同章跳转仅恢复滚动位置
  if (state.chapter && state.chapter.bookId === bookId && state.chapterIndex === targetIdx) {
    state.scrollRatio = targetRatio;
    state.readPercent = computeReadPercent(targetIdx, targetRatio, total);
    state.restoreRequest = {
      token: ++restoreToken,
      anchorId: options?.anchorId !== undefined ? options.anchorId : null,
      anchorSnippet: targetSnippet,
      highlightId: targetHighlightId,
      scrollRatio: targetRatio,
    };
    return;
  }

  const seq = ++loadSeq;
  if (
    prefetchedNext &&
    prefetchedNext.bookId === bookId &&
    prefetchedNext.chapterIndex === targetIdx &&
    prefetchedNext.zhMode === zhMode
  ) {
    const cached = prefetchedNext.content;
    prefetchedNext = null;
    state.chapter = cached;
    state.chapterRenderSeq += 1;
    state.chapterIndex = targetIdx;
    state.scrollRatio = targetRatio;
    state.readPercent = computeReadPercent(targetIdx, targetRatio, total);
    state.error = null;
    state.restoreRequest = {
      token: ++restoreToken,
      anchorId: options?.anchorId !== undefined ? options.anchorId : cached.anchorId,
      anchorSnippet: targetSnippet,
      highlightId: targetHighlightId,
      scrollRatio: targetRatio,
    };
    void persistProgress(targetRatio, targetSnippet, targetIdx);
    schedulePrefetchNext(bookId, targetIdx, total);
    return;
  }

  clearPrefetch();
  state.chapterLoading = true;
  state.error = null;
  try {
    const content = await getChapterContent(bookId, targetIdx, zhMode);
    if (seq !== loadSeq || state.book?.summary.id !== bookId) return;
    state.chapter = content;
    state.chapterRenderSeq += 1;
    state.chapterIndex = targetIdx;
    state.scrollRatio = targetRatio;
    state.readPercent = computeReadPercent(targetIdx, targetRatio, total);
    state.restoreRequest = {
      token: ++restoreToken,
      anchorId: options?.anchorId !== undefined ? options.anchorId : content.anchorId,
      anchorSnippet: targetSnippet,
      highlightId: targetHighlightId,
      scrollRatio: targetRatio,
    };
    void persistProgress(targetRatio, targetSnippet, targetIdx);
    schedulePrefetchNext(bookId, targetIdx, total);
  } catch (err) {
    if (seq === loadSeq) {
      const msg = formatApiError(err, "加载章节失败");
      state.error = msg;
      toastStore.error(msg);
    }
  } finally {
    if (seq === loadSeq) {
      state.chapterLoading = false;
    }
  }
}

async function reloadForZhConvert() {
  const book = state.book;
  if (!book) return;
  const bookId = book.summary.id;
  const zhMode = effectiveZhMode();
  const currentIdx = state.chapterIndex;
  const currentRatio = state.scrollRatio;
  const seq = ++loadSeq;
  clearPrefetch();

  try {
    const [chapters, content] = await Promise.all([
      getChapters(bookId, zhMode),
      book.summary.totalChapters > 0
        ? getChapterContent(bookId, currentIdx, zhMode)
        : Promise.resolve(null),
    ]);
    if (seq !== loadSeq || state.book?.summary.id !== bookId) return;
    state.chapters = chapters;
    state.chapter = content;
    state.chapterRenderSeq += 1;
    state.restoreRequest = {
      token: ++restoreToken,
      anchorId: null,
      anchorSnippet: "",
      scrollRatio: currentRatio,
    };
    schedulePrefetchNext(bookId, currentIdx, book.summary.totalChapters);
  } catch (err) {
    if (seq === loadSeq) {
      toastStore.error(formatApiError(err, "切换繁简显示失败"));
    }
  }
}

async function followEpubHref(targetHref: string) {
  const book = state.book;
  if (!book || book.summary.format !== "epub") return;
  try {
    const resolved = await resolveEpubHref(book.summary.id, state.chapterIndex, targetHref);
    if (!resolved) {
      toastStore.info("未找到对应的书内链接目标");
      return;
    }
    await goToChapter(resolved.chapterIndex, {
      scrollRatio: 0,
      anchorId: resolved.fragment,
    });
  } catch (err) {
    toastStore.error(formatApiError(err, "跳转书内链接失败"));
  }
}

function updateLiveScroll(scrollRatio: number) {
  const total = state.book?.summary.totalChapters ?? 0;
  state.scrollRatio = scrollRatio;
  state.readPercent = computeReadPercent(state.chapterIndex, scrollRatio, total);
}

async function persistProgress(
  scrollRatio: number,
  anchorSnippet: string,
  chapterIndex = state.chapterIndex,
): Promise<ReadingProgress | null> {
  const book = state.book;
  if (!book) return null;
  try {
    const saved = await saveReadingProgress({
      bookId: book.summary.id,
      chapterIndex,
      scrollRatio,
      anchorSnippet,
    });
    if (state.book?.summary.id === saved.bookId && state.chapterIndex === saved.chapterIndex) {
      state.readPercent = saved.readPercent;
    }
    return saved;
  } catch {
    return null;
  }
}

async function addBookmarkAt(scrollRatio: number, excerpt: string) {
  const book = state.book;
  if (!book || book.summary.totalChapters === 0) return;
  try {
    const created = await createBookmark({
      bookId: book.summary.id,
      chapterIndex: state.chapterIndex,
      scrollRatio,
      excerpt: excerpt || state.chapter?.title || "",
    });
    state.bookmarks = await listBookmarks(book.summary.id);
    toastStore.success(`已添加书签（${created.chapterTitle}）`);
  } catch (err) {
    toastStore.error(formatApiError(err, "添加书签失败"));
  }
}

async function reloadCurrentBook(): Promise<void> {
  const bookId = state.book?.summary.id;
  if (!bookId) return;
  const seq = ++loadSeq;
  clearPrefetch();
  state.chapterLoading = true;
  state.error = null;
  try {
    const [detail, progress] = await Promise.all([
      getBookDetail(bookId),
      getReadingProgress(bookId),
    ]);
    if (seq !== loadSeq || state.book?.summary.id !== bookId) return;
    state.book = detail;
    const zhMode = detail.zhConvertOverride ?? settingsStore.state.data.zhConvert;
    const total = detail.summary.totalChapters;
    const targetIdx = total > 0 ? Math.min(Math.max(0, progress.chapterIndex), total - 1) : 0;
    const [chapters, content, bookmarks, highlights] = await Promise.all([
      getChapters(bookId, zhMode),
      total > 0 ? getChapterContent(bookId, targetIdx, zhMode) : Promise.resolve(null),
      listBookmarks(bookId),
      listBookHighlights(bookId),
    ]);
    if (seq !== loadSeq || state.book?.summary.id !== bookId) return;
    state.chapters = chapters;
    state.chapter = content;
    state.chapterRenderSeq += 1;
    state.bookmarks = bookmarks;
    state.highlights = highlights;
    state.chapterIndex = targetIdx;
    state.scrollRatio = progress.scrollRatio;
    state.readPercent = computeReadPercent(targetIdx, progress.scrollRatio, total);
    state.restoreRequest = {
      token: ++restoreToken,
      anchorId: null,
      anchorSnippet: progress.anchorSnippet,
      scrollRatio: progress.scrollRatio,
    };
    schedulePrefetchNext(bookId, targetIdx, total);
  } catch (err) {
    if (seq === loadSeq) {
      toastStore.error(formatApiError(err, "刷新章节内容失败"));
    }
  } finally {
    if (seq === loadSeq) {
      state.chapterLoading = false;
    }
  }
}

/** 将 WebDAV 远端更新的阅读进度平滑应用到当前正在阅读的书籍（不反向写回覆盖远端时间戳） */
async function applyRemoteProgressUpdate(update: WebDavProgressUpdate): Promise<boolean> {
  const book = state.book;
  if (!book || book.summary.id !== update.bookId) return false;
  const total = book.summary.totalChapters;
  if (total <= 0) return false;

  const bookId = book.summary.id;
  const targetIdx = Math.min(Math.max(0, update.chapterIndex), total - 1);
  const targetRatio = Number.isFinite(update.scrollRatio)
    ? Math.min(1, Math.max(0, update.scrollRatio))
    : 0;
  const targetSnippet = update.anchorSnippet ?? "";
  const zhMode = effectiveZhMode();

  const [bookmarks, highlights] = await Promise.all([
    listBookmarks(bookId).catch(() => state.bookmarks),
    listBookHighlights(bookId).catch(() => state.highlights),
  ]);
  if (state.book?.summary.id !== bookId) return false;
  state.bookmarks = bookmarks;
  state.highlights = highlights;

  if (state.chapter && state.chapter.bookId === bookId && state.chapterIndex === targetIdx) {
    state.scrollRatio = targetRatio;
    state.readPercent = computeReadPercent(targetIdx, targetRatio, total);
    state.restoreRequest = {
      token: ++restoreToken,
      anchorId: null,
      anchorSnippet: targetSnippet,
      scrollRatio: targetRatio,
    };
    return true;
  }

  const seq = ++loadSeq;
  clearPrefetch();
  state.chapterLoading = true;
  try {
    const content = await getChapterContent(bookId, targetIdx, zhMode);
    if (seq !== loadSeq || state.book?.summary.id !== bookId) return false;
    state.chapter = content;
    state.chapterRenderSeq += 1;
    state.chapterIndex = targetIdx;
    state.scrollRatio = targetRatio;
    state.readPercent = computeReadPercent(targetIdx, targetRatio, total);
    state.restoreRequest = {
      token: ++restoreToken,
      anchorId: null,
      anchorSnippet: targetSnippet,
      scrollRatio: targetRatio,
    };
    schedulePrefetchNext(bookId, targetIdx, total);
    return true;
  } catch {
    return false;
  } finally {
    if (seq === loadSeq) {
      state.chapterLoading = false;
    }
  }
}

async function refreshCurrentAnnotations(): Promise<void> {
  const bookId = state.book?.summary.id;
  if (!bookId) return;
  try {
    const [bookmarks, highlights] = await Promise.all([
      listBookmarks(bookId),
      listBookHighlights(bookId),
    ]);
    if (state.book?.summary.id === bookId) {
      state.bookmarks = bookmarks;
      state.highlights = highlights;
    }
  } catch {
    // 后台静默刷新失败不打扰阅读
  }
}

async function editBookmarkNote(bookmarkId: number, note: string): Promise<boolean> {
  try {
    const updated = await updateBookmarkNote(bookmarkId, note);
    const idx = state.bookmarks.findIndex((item) => item.id === bookmarkId);
    if (idx !== -1) {
      state.bookmarks[idx] = updated;
    }
    toastStore.success("书签备注已保存");
    return true;
  } catch (err) {
    toastStore.error(formatApiError(err, "保存书签备注失败"));
    return false;
  }
}

async function removeBookmark(bookmarkId: number) {
  const book = state.book;
  if (!book) return;
  try {
    await deleteBookmark(bookmarkId);
    state.bookmarks = state.bookmarks.filter((item) => item.id !== bookmarkId);
  } catch (err) {
    toastStore.error(formatApiError(err, "删除书签失败"));
  }
}

async function addHighlight(input: {
  quoteText: string;
  prefixContext: string;
  suffixContext: string;
  color: HighlightColor;
  note?: string;
}): Promise<BookHighlight | null> {
  const book = state.book;
  if (!book || book.summary.totalChapters === 0) return null;
  try {
    const created = await createBookHighlight({
      bookId: book.summary.id,
      chapterIndex: state.chapterIndex,
      quoteText: input.quoteText,
      prefixContext: input.prefixContext,
      suffixContext: input.suffixContext,
      color: input.color,
      note: input.note,
    });
    state.highlights = [...state.highlights, created].sort(
      (a, b) => a.chapterIndex - b.chapterIndex || a.createdAt - b.createdAt || a.id.localeCompare(b.id),
    );
    return created;
  } catch (err) {
    toastStore.error(formatApiError(err, "添加高亮标注失败"));
    return null;
  }
}

async function editHighlight(
  highlightId: string,
  patch: { color?: HighlightColor; note?: string },
): Promise<BookHighlight | null> {
  try {
    const updated = await updateBookHighlight(highlightId, patch);
    const idx = state.highlights.findIndex((item) => item.id === highlightId);
    if (idx !== -1) {
      state.highlights.splice(idx, 1, updated);
    }
    return updated;
  } catch (err) {
    toastStore.error(formatApiError(err, "更新标注失败"));
    return null;
  }
}

async function removeHighlight(highlightId: string): Promise<boolean> {
  try {
    await deleteBookHighlight(highlightId);
    state.highlights = state.highlights.filter((item) => item.id !== highlightId);
    return true;
  } catch (err) {
    toastStore.error(formatApiError(err, "删除标注失败"));
    return false;
  }
}

function toggleDrawer(drawer: Exclude<ReaderDrawer, null>) {
  const next = state.activeDrawer === drawer ? null : drawer;
  if (state.activeDrawer === "search" && next !== "search") {
    void cancelBookSearch();
  }
  state.activeDrawer = next;
}

function closeDrawer() {
  if (state.activeDrawer === "search") {
    void cancelBookSearch();
  }
  state.activeDrawer = null;
}

function closeBook() {
  loadSeq += 1;
  clearPrefetch();
  void cancelBookSearch();
  state.book = null;
  state.chapters = [];
  state.chapter = null;
  state.chapterRenderSeq += 1;
  state.bookmarks = [];
  state.highlights = [];
  state.chapterIndex = 0;
  state.scrollRatio = 0;
  state.readPercent = 0;
  state.error = null;
  state.activeDrawer = null;
  state.lightboxSrc = null;
  state.restoreRequest = null;
}

export const readerStore = {
  state,
  openBook,
  goToChapter,
  reloadForZhConvert,
  reloadCurrentBook,
  applyRemoteProgressUpdate,
  refreshCurrentAnnotations,
  followEpubHref,
  updateLiveScroll,
  persistProgress,
  addBookmarkAt,
  editBookmarkNote,
  removeBookmark,
  addHighlight,
  editHighlight,
  removeHighlight,
  toggleDrawer,
  closeDrawer,
  closeBook,
};
