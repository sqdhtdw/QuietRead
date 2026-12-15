import { reactive } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import {
  batchDeleteBooks,
  batchUpdateBooksStatus,
  createShelfGroup,
  deleteBook,
  deleteShelfGroup,
  getBookStatusCounts,
  getBooks,
  importBooks,
  listShelfGroups,
  renameShelfGroup,
  reorderShelfGroups,
  reparseBook,
  revealBookInExplorer,
  setBooksGroup,
  toggleBookPin,
} from "@/api/books";
import { formatApiError } from "@/api/client";
import { createTag, deleteTag, listTags, renameTag, setBookTags } from "@/api/tags";
import type {
  BookQuery,
  BookSortBy,
  BookStatusCounts,
  BookStatusFilter,
  BookSummary,
  ImportProgressEvent,
  LibraryViewMode,
  ReadingStatus,
  ShelfGroupItem,
  TagItem,
} from "@/types";
import { toastStore } from "./toast";

export interface ImportPathsOptions {
  /** 单本导入/匹配完成时，在 Toast 提供「立即阅读」操作按钮 */
  onOpenBook?: (bookId: string) => void;
}

export type ShelfGroupFilter =
  | { mode: "all" }
  | { mode: "ungrouped" }
  | { mode: "group"; name: string };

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
  groups: ShelfGroupItem[];
  allBooksCount: number;
  ungroupedCount: number;
  statusCounts: BookStatusCounts;
  loading: boolean;
  importing: boolean;
  importProgress: ImportProgressEvent | null;
  groupFilter: ShelfGroupFilter;
  statusFilter: BookStatusFilter;
  tagIdFilter: number | null;
  keyword: string;
  sortBy: BookSortBy;
  viewMode: LibraryViewMode;
  batchMode: boolean;
  selectedBookIds: string[];
  lastSelectedBookId: string | null;
  externalSourceKeys: Record<string, string>;
}>({
  books: [],
  tags: [],
  groups: [],
  allBooksCount: 0,
  ungroupedCount: 0,
  statusCounts: { all: 0, reading: 0, unread: 0, finished: 0 },
  loading: false,
  importing: false,
  importProgress: null,
  groupFilter: { mode: "all" },
  statusFilter: "all",
  tagIdFilter: null,
  keyword: "",
  sortBy: "recent",
  viewMode: readStoredViewMode(),
  batchMode: false,
  selectedBookIds: [],
  lastSelectedBookId: null,
  externalSourceKeys: {},
});

function buildCurrentQuery(): BookQuery {
  return {
    status: state.statusFilter,
    tagId: state.tagIdFilter,
    keyword: state.keyword,
    sortBy: state.sortBy,
    groupName: state.groupFilter.mode === "group" ? state.groupFilter.name : null,
    ungroupedOnly: state.groupFilter.mode === "ungrouped",
  };
}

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

function setGroupFilter(filter: ShelfGroupFilter) {
  state.groupFilter = filter;
  if (state.batchMode) {
    state.selectedBookIds = [];
    state.lastSelectedBookId = null;
  }
  void fetchBooks();
}

async function fetchBooks() {
  const seq = ++querySeq;
  state.loading = true;
  const query = buildCurrentQuery();
  try {
    const [list, counts] = await Promise.all([getBooks(query), getBookStatusCounts(query)]);
    if (seq === querySeq) {
      state.books = list;
      state.statusCounts = counts;
      if (state.selectedBookIds.length > 0) {
        const visibleSet = new Set(list.map((b) => b.id));
        state.selectedBookIds = state.selectedBookIds.filter((id) => visibleSet.has(id));
      }
      const isUnfiltered =
        state.groupFilter.mode === "all" &&
        state.statusFilter === "all" &&
        state.tagIdFilter === null &&
        state.keyword.trim() === "";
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

async function fetchGroups() {
  try {
    const [groups, allCounts, ungroupedCounts] = await Promise.all([
      listShelfGroups(),
      getBookStatusCounts({}),
      getBookStatusCounts({ ungroupedOnly: true }),
    ]);
    state.groups = groups;
    state.allBooksCount = allCounts.all;
    state.ungroupedCount = ungroupedCounts.all;
    if (
      state.groupFilter.mode === "group" &&
      !groups.some((g) => g.name === (state.groupFilter as { mode: "group"; name: string }).name)
    ) {
      state.groupFilter = { mode: "all" };
    }
  } catch (err) {
    toastStore.error(formatApiError(err, "加载书架分组失败"));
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
  await Promise.all([fetchGroups(), fetchTags()]);
  await fetchBooks();
}

function enterBatchMode(initialBookId?: string) {
  state.batchMode = true;
  if (initialBookId) {
    state.selectedBookIds = [initialBookId];
    state.lastSelectedBookId = initialBookId;
  } else {
    state.selectedBookIds = [];
    state.lastSelectedBookId = null;
  }
}

function exitBatchMode() {
  state.batchMode = false;
  state.selectedBookIds = [];
  state.lastSelectedBookId = null;
}

function toggleSelectBook(bookId: string, shiftKey = false) {
  if (shiftKey && state.lastSelectedBookId) {
    const ids = state.books.map((b) => b.id);
    const startIdx = ids.indexOf(state.lastSelectedBookId);
    const endIdx = ids.indexOf(bookId);
    if (startIdx !== -1 && endIdx !== -1) {
      const [lo, hi] = startIdx <= endIdx ? [startIdx, endIdx] : [endIdx, startIdx];
      const range = ids.slice(lo, hi + 1);
      const merged = new Set(state.selectedBookIds);
      for (const id of range) {
        merged.add(id);
      }
      state.selectedBookIds = Array.from(merged);
      state.lastSelectedBookId = bookId;
      return;
    }
  }

  const idx = state.selectedBookIds.indexOf(bookId);
  if (idx === -1) {
    state.selectedBookIds = [...state.selectedBookIds, bookId];
  } else {
    state.selectedBookIds = state.selectedBookIds.filter((id) => id !== bookId);
  }
  state.lastSelectedBookId = bookId;
}

function selectAllVisible() {
  state.selectedBookIds = state.books.map((b) => b.id);
  state.lastSelectedBookId = state.books.length > 0 ? state.books[state.books.length - 1].id : null;
}

function clearSelection() {
  state.selectedBookIds = [];
  state.lastSelectedBookId = null;
}

async function addGroup(name: string): Promise<boolean> {
  try {
    await createShelfGroup(name);
    await fetchGroups();
    toastStore.success(`已新建分组「${name.trim()}」`);
    return true;
  } catch (err) {
    toastStore.error(formatApiError(err, "新建分组失败"));
    return false;
  }
}

async function editGroup(oldName: string, newName: string): Promise<boolean> {
  try {
    await renameShelfGroup(oldName, newName);
    if (state.groupFilter.mode === "group" && state.groupFilter.name === oldName) {
      state.groupFilter = { mode: "group", name: newName.trim() };
    }
    await refreshAll();
    toastStore.success(`分组已重命名为「${newName.trim()}」`);
    return true;
  } catch (err) {
    toastStore.error(formatApiError(err, "重命名分组失败"));
    return false;
  }
}

async function moveGroupOrder(name: string, direction: -1 | 1): Promise<void> {
  const names = state.groups.map((g) => g.name);
  const idx = names.indexOf(name);
  const target = idx + direction;
  if (idx === -1 || target < 0 || target >= names.length) return;
  const next = [...names];
  const [moved] = next.splice(idx, 1);
  next.splice(target, 0, moved);
  try {
    await reorderShelfGroups(next);
    await fetchGroups();
  } catch (err) {
    toastStore.error(formatApiError(err, "调整分组顺序失败"));
  }
}

async function removeGroup(name: string): Promise<void> {
  try {
    await deleteShelfGroup(name);
    if (state.groupFilter.mode === "group" && state.groupFilter.name === name) {
      state.groupFilter = { mode: "all" };
    }
    await refreshAll();
    toastStore.info(`已删除分组「${name}」，原组内书籍已归入未分组`);
  } catch (err) {
    toastStore.error(formatApiError(err, "删除分组失败"));
  }
}

async function moveBooksToGroup(bookIds: string[], groupName: string): Promise<boolean> {
  if (bookIds.length === 0) return false;
  try {
    const count = await setBooksGroup(bookIds, groupName);
    await refreshAll();
    const label = groupName.trim() ? `「${groupName.trim()}」` : "「未分组」";
    toastStore.success(`已将 ${count} 本书移至${label}`);
    return true;
  } catch (err) {
    toastStore.error(formatApiError(err, "移动分组失败"));
    return false;
  }
}

async function batchMarkStatus(readingStatus: ReadingStatus): Promise<boolean> {
  const ids = [...state.selectedBookIds];
  if (ids.length === 0) return false;
  try {
    const count = await batchUpdateBooksStatus(ids, readingStatus);
    await refreshAll();
    const label =
      readingStatus === "finished" ? "已读完" : readingStatus === "unread" ? "未读" : "在读";
    toastStore.success(`已将 ${count} 本书标记为${label}`);
    return true;
  } catch (err) {
    toastStore.error(formatApiError(err, "批量更新阅读状态失败"));
    return false;
  }
}

async function batchRemoveSelected(deleteLocalCache: boolean): Promise<boolean> {
  const ids = [...state.selectedBookIds];
  if (ids.length === 0) return false;
  try {
    const count = await batchDeleteBooks(ids, deleteLocalCache);
    state.selectedBookIds = [];
    state.lastSelectedBookId = null;
    await refreshAll();
    toastStore.success(
      deleteLocalCache
        ? `已移出 ${count} 本书并清理本地缓存`
        : `已从书架移出 ${count} 本书`,
    );
    return true;
  } catch (err) {
    toastStore.error(formatApiError(err, "批量移除书籍失败"));
    return false;
  }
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

/** 导入指定路径数组（支持文件与文件夹，后端递归展开最多 5 层子目录），返回第一本成功导入或已存在的书籍 ID */
async function importFromPaths(
  rawPaths: string[],
  options?: ImportPathsOptions,
): Promise<string | null> {
  const cleanedPaths = Array.from(
    new Set(rawPaths.map((p) => p.trim()).filter((p) => p.length > 0)),
  );
  if (cleanedPaths.length === 0) {
    return null;
  }

  state.importing = true;
  try {
    const results = await importBooks(cleanedPaths);
    if (results.length === 0) {
      toastStore.info("未发现可导入的 .epub 或 .txt 书籍");
      return null;
    }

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
      const singleBook = results[0].book;
      const openAction =
        options?.onOpenBook && singleBook
          ? {
              label: "立即阅读",
              onClick: () => options.onOpenBook?.(singleBook.id),
            }
          : undefined;
      const toastDuration = openAction ? 4800 : undefined;

      if (importedCount === 1) {
        toastStore.success(`已导入《${singleBook?.title ?? "书籍"}》`, toastDuration, openAction);
      } else if (duplicateCount === 1) {
        toastStore.info(`《${singleBook?.title ?? "该书"}》已在书架中`, toastDuration, openAction);
      } else {
        toastStore.error(firstError || "导入失败");
      }
    } else {
      const parts: string[] = [];
      if (importedCount > 0) parts.push(`新增导入 ${importedCount} 本`);
      if (duplicateCount > 0) parts.push(`跳过重复 ${duplicateCount} 本`);
      if (failedCount > 0) parts.push(`失败 ${failedCount} 本`);
      if (failedCount > 0) {
        toastStore.error(`${parts.join("，")}${firstError ? `（${firstError}）` : ""}`);
      } else if (importedCount > 0) {
        toastStore.success(parts.join("，"));
      } else {
        toastStore.info(parts.join("，"));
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
  setGroupFilter,
  fetchBooks,
  fetchGroups,
  fetchTags,
  refreshAll,
  enterBatchMode,
  exitBatchMode,
  toggleSelectBook,
  selectAllVisible,
  clearSelection,
  addGroup,
  editGroup,
  moveGroupOrder,
  removeGroup,
  moveBooksToGroup,
  batchMarkStatus,
  batchRemoveSelected,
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
