import { reactive } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import {
  deleteBook,
  getBooks,
  importBooks,
  reparseBook,
  revealBookInExplorer,
  toggleBookPin,
} from "@/api/books";
import { formatApiError } from "@/api/client";
import { createTag, deleteTag, listTags, renameTag, setBookTags } from "@/api/tags";
import type {
  BookSortBy,
  BookStatusFilter,
  BookSummary,
  ImportProgressEvent,
  LibraryViewMode,
  TagItem,
} from "@/types";
import { isSupportedBookPath } from "@/utils/format";
import { toastStore } from "./toast";

const VIEW_MODE_KEY = "quietread.library.viewMode";

function readStoredViewMode(): LibraryViewMode {
  try {
    return window.localStorage.getItem(VIEW_MODE_KEY) === "list" ? "list" : "grid";
  } catch {
    return "grid";
  }
}

const state = reactive<{
  books: BookSummary[];
  tags: TagItem[];
  loading: boolean;
  importing: boolean;
  importProgress: ImportProgressEvent | null;
  statusFilter: BookStatusFilter;
  tagIdFilter: number | null;
  keyword: string;
  sortBy: BookSortBy;
  viewMode: LibraryViewMode;
  externalSourceKeys: Record<string, string>;
}>({
  books: [],
  tags: [],
  loading: false,
  importing: false,
  importProgress: null,
  statusFilter: "all",
  tagIdFilter: null,
  keyword: "",
  sortBy: "recent",
  viewMode: readStoredViewMode(),
  externalSourceKeys: {},
});

function syncExternalKeysFromList(list: BookSummary[]) {
  const next: Record<string, string> = {};
  for (const book of list) {
    if (book.externalSourceKey) {
      next[book.externalSourceKey] = book.id;
    }
  }
  state.externalSourceKeys = next;
}

function hasExternalSourceKey(key: string): boolean {
  return Boolean(state.externalSourceKeys[key]);
}

async function refreshExternalKeys() {
  try {
    const allBooks = await getBooks({ status: "all", tagId: null, keyword: "", sortBy: "recent" });
    syncExternalKeysFromList(allBooks);
  } catch {
    // 忽略索引同步异常
  }
}

let querySeq = 0;

function setViewMode(mode: LibraryViewMode) {
  state.viewMode = mode;
  try {
    window.localStorage.setItem(VIEW_MODE_KEY, mode);
  } catch {
    // 忽略存储不可用
  }
}

function setImportProgress(progress: ImportProgressEvent | null) {
  state.importProgress = progress;
}

async function fetchBooks() {
  const seq = ++querySeq;
  state.loading = true;
  try {
    const list = await getBooks({
      status: state.statusFilter,
      tagId: state.tagIdFilter,
      keyword: state.keyword,
      sortBy: state.sortBy,
    });
    if (seq === querySeq) {
      state.books = list;
      const isUnfiltered =
        state.statusFilter === "all" && state.tagIdFilter === null && state.keyword.trim() === "";
      if (isUnfiltered) {
        syncExternalKeysFromList(list);
      }
    }
  } catch (err) {
    if (seq === querySeq) {
      toastStore.error(formatApiError(err, "加载书架失败"));
    }
  } finally {
    if (seq === querySeq) {
      state.loading = false;
    }
  }
}

async function fetchTags() {
  try {
    state.tags = await listTags();
    if (state.tagIdFilter !== null && !state.tags.some((t) => t.id === state.tagIdFilter)) {
      state.tagIdFilter = null;
    }
  } catch (err) {
    toastStore.error(formatApiError(err, "加载标签失败"));
  }
}

async function refreshAll() {
  await Promise.all([fetchBooks(), fetchTags()]);
}

async function pickAndImportFiles(): Promise<string | null> {
  try {
    const selected = await open({
      title: "选择要导入的电子书",
      multiple: true,
      directory: false,
      filters: [{ name: "电子书文件", extensions: ["txt", "epub"] }],
    });
    if (!selected) return null;
    const paths = Array.isArray(selected) ? selected : [selected];
    return await importFromPaths(paths);
  } catch (err) {
    toastStore.error(formatApiError(err, "打开文件选择器失败"));
    return null;
  }
}

/** 导入指定路径数组，返回第一本成功导入或已存在的书籍 ID（便于单实例直接打开） */
async function importFromPaths(rawPaths: string[]): Promise<string | null> {
  const validPaths = Array.from(new Set(rawPaths.filter(isSupportedBookPath)));
  if (validPaths.length === 0) {
    if (rawPaths.length > 0) {
      toastStore.info("仅支持导入 .txt 与 .epub 格式文件");
    }
    return null;
  }

  state.importing = true;
  try {
    const results = await importBooks(validPaths);
    let importedCount = 0;
    let duplicateCount = 0;
    let failedCount = 0;
    let firstError = "";
    let firstBookId: string | null = null;

    for (const item of results) {
      if (item.status === "imported") {
        importedCount += 1;
        if (!firstBookId && item.book) firstBookId = item.book.id;
      } else if (item.status === "duplicate") {
        duplicateCount += 1;
        if (!firstBookId && item.book) firstBookId = item.book.id;
      } else {
        failedCount += 1;
        if (!firstError && item.error) firstError = item.error;
      }
    }

    if (importedCount > 0 || duplicateCount > 0) {
      await refreshAll();
    }

    if (results.length === 1) {
      if (importedCount === 1) {
        toastStore.success(`已导入《${results[0].book?.title ?? "书籍"}》`);
      } else if (duplicateCount === 1) {
        toastStore.info(`《${results[0].book?.title ?? "该书"}》已在书架中`);
      } else {
        toastStore.error(firstError || "导入失败");
      }
    } else {
      const parts: string[] = [];
      if (importedCount > 0) parts.push(`导入 ${importedCount} 本`);
      if (duplicateCount > 0) parts.push(`跳过重复 ${duplicateCount} 本`);
      if (failedCount > 0) parts.push(`失败 ${failedCount} 本`);
      if (failedCount > 0) {
        toastStore.error(`${parts.join("，")}${firstError ? `（${firstError}）` : ""}`);
      } else {
        toastStore.success(parts.join("，"));
      }
    }

    return firstBookId;
  } catch (err) {
    toastStore.error(formatApiError(err, "导入书籍失败"));
    return null;
  } finally {
    state.importing = false;
    state.importProgress = null;
  }
}

async function togglePin(book: BookSummary) {
  try {
    const pinned = await toggleBookPin(book.id);
    toastStore.info(pinned ? `已置顶《${book.title}》` : `已取消置顶《${book.title}》`);
    await fetchBooks();
  } catch (err) {
    toastStore.error(formatApiError(err, "更新置顶状态失败"));
  }
}

async function removeBook(book: BookSummary) {
  try {
    await deleteBook(book.id);
    toastStore.success(`已移出《${book.title}》`);
    await refreshAll();
  } catch (err) {
    toastStore.error(formatApiError(err, "移出书籍失败"));
  }
}

async function reparse(book: BookSummary) {
  try {
    const result = await reparseBook(book.id);
    if (result.notice) {
      toastStore.info(result.notice, 4000);
    } else {
      toastStore.success(`已重新解析《${book.title}》（共 ${result.book.summary.totalChapters} 章）`);
    }
    await fetchBooks();
  } catch (err) {
    toastStore.error(formatApiError(err, "重新解析失败"));
  }
}

async function revealInExplorer(book: BookSummary) {
  try {
    await revealBookInExplorer(book.id);
  } catch (err) {
    toastStore.error(formatApiError(err, "无法打开源文件位置"));
  }
}

async function addTag(name: string): Promise<TagItem | null> {
  try {
    const created = await createTag(name);
    await fetchTags();
    toastStore.success(`已创建标签「${created.name}」`);
    return created;
  } catch (err) {
    toastStore.error(formatApiError(err, "创建标签失败"));
    return null;
  }
}

async function editTag(tagId: number, name: string) {
  try {
    const updated = await renameTag(tagId, name);
    await fetchTags();
    toastStore.success(`已重命名为「${updated.name}」`);
  } catch (err) {
    toastStore.error(formatApiError(err, "重命名标签失败"));
  }
}

async function removeTag(tag: TagItem) {
  try {
    await deleteTag(tag.id);
    if (state.tagIdFilter === tag.id) {
      state.tagIdFilter = null;
    }
    await refreshAll();
    toastStore.info(`已删除标签「${tag.name}」`);
  } catch (err) {
    toastStore.error(formatApiError(err, "删除标签失败"));
  }
}

async function assignTags(bookId: string, tagIds: number[]) {
  await setBookTags(bookId, tagIds);
}

export const libraryStore = {
  state,
  hasExternalSourceKey,
  refreshExternalKeys,
  setViewMode,
  setImportProgress,
  fetchBooks,
  fetchTags,
  refreshAll,
  pickAndImportFiles,
  importFromPaths,
  togglePin,
  removeBook,
  reparse,
  revealInExplorer,
  addTag,
  editTag,
  removeTag,
  assignTags,
};
