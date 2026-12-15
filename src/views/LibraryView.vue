<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { confirm } from "@tauri-apps/plugin-dialog";
import {
  BarChart2,
  BookOpen,
  CheckSquare,
  Folder,
  FolderPlus,
  Menu,
  Moon,
  Search,
  Settings,
  Sun,
  Upload,
  X,
} from "lucide-vue-next";
import DrawerShell from "@/components/layout/DrawerShell.vue";
import TitleBar from "@/components/layout/TitleBar.vue";
import BatchActionBar from "@/components/library/BatchActionBar.vue";
import BatchDeleteDialog from "@/components/library/BatchDeleteDialog.vue";
import BookCard from "@/components/library/BookCard.vue";
import BookContextMenu from "@/components/library/BookContextMenu.vue";
import BookMetaDialog from "@/components/library/BookMetaDialog.vue";
import BookSearchDialog from "@/components/library/BookSearchDialog.vue";
import ReadingStatsDialog from "@/components/library/ReadingStatsDialog.vue";
import ShelfGroupBar from "@/components/library/ShelfGroupBar.vue";
import TagFilterBar from "@/components/library/TagFilterBar.vue";
import PurifyRuleDrawer from "@/components/settings/PurifyRuleDrawer.vue";
import SystemSettingsDialog from "@/components/settings/SystemSettingsDialog.vue";
import { libraryStore } from "@/stores/library";
import { providerStore } from "@/stores/provider";
import { settingsStore } from "@/stores/settings";
import type { BookSummary, SettingsTabId, TagItem } from "@/types";
import { isIosPlatform } from "@/utils/platform";

const emit = defineEmits<{
  openBook: [bookId: string];
}>();

const lib = libraryStore.state;
const searchDraft = ref(lib.keyword);
let searchTimer: number | null = null;

const contextMenu = ref<{ book: BookSummary | null; x: number; y: number }>({
  book: null,
  x: 0,
  y: 0,
});
const editingBookId = ref<string | null>(null);
const purifyTarget = ref<{ id: string; title: string } | null>(null);
const settingsOpen = ref(false);
const settingsInitialTab = ref<SettingsTabId>("general");
const searchDialogOpen = ref(false);
const statsOpen = ref(false);
const batchDeleteOpen = ref(false);
const batchDeleting = ref(false);
const mobileMenuOpen = ref(false);
const isNarrowViewport = ref(typeof window !== "undefined" ? window.innerWidth < 640 : false);

function syncNarrowViewport() {
  if (typeof window === "undefined") return;
  isNarrowViewport.value = window.innerWidth < 640;
  if (!isNarrowViewport.value && mobileMenuOpen.value) {
    mobileMenuOpen.value = false;
  }
}

const useMobileEmptyCopy = computed(() => isIosPlatform() || isNarrowViewport.value);
const emptyShelfDesc = computed(() =>
  useMobileEmptyCopy.value
    ? "点击下方按钮从系统「文件」导入 TXT、EPUB 书籍，或在其他应用中选择「用 QuietRead 打开」。"
    : "将本地 TXT、EPUB 文件或文件夹拖入窗口，或点击下方按钮导入。",
);

function selectGroupFromDrawer(filter: Parameters<typeof libraryStore.setGroupFilter>[0]) {
  libraryStore.setGroupFilter(filter);
  mobileMenuOpen.value = false;
}

function openSettingsAt(tab: SettingsTabId) {
  settingsInitialTab.value = tab;
  settingsOpen.value = true;
}

const selectedSet = computed(() => new Set(lib.selectedBookIds));

const tagNameMap = computed(() => {
  const map = new Map<number, string>();
  for (const tag of lib.tags) {
    map.set(tag.id, tag.name);
  }
  return map;
});

const hasActiveFilter = computed(
  () =>
    lib.groupFilter.mode !== "all" ||
    lib.statusFilter !== "all" ||
    lib.tagIdFilter !== null ||
    lib.keyword.trim().length > 0,
);

const importStageText = computed(() => {
  const p = lib.importProgress;
  if (!p) return "正在导入书籍…";
  const stageMap = {
    hashing: "校验文件",
    normalizing: "转码清洗",
    indexing: "构建目录索引",
    done: "完成",
  } as const;
  return `正在导入 (${p.current}/${p.total})：${p.fileName} · ${stageMap[p.stage] ?? "处理中"}`;
});

const isDark = computed(() => settingsStore.effectiveTheme.value === "ink");

function toggleQuickTheme() {
  void settingsStore.selectManualTheme(isDark.value ? "paper" : "ink");
}

watch(searchDraft, (value) => {
  if (searchTimer !== null) {
    window.clearTimeout(searchTimer);
  }
  searchTimer = window.setTimeout(() => {
    lib.keyword = value;
    void libraryStore.fetchBooks();
  }, 180);
});

function clearSearch() {
  searchDraft.value = "";
  lib.keyword = "";
  void libraryStore.fetchBooks();
}

function resetFilters() {
  searchDraft.value = "";
  lib.keyword = "";
  lib.groupFilter = { mode: "all" };
  lib.statusFilter = "all";
  lib.tagIdFilter = null;
  void libraryStore.fetchBooks();
}

function resolveTagNames(tagIds: number[]): string[] {
  const names: string[] = [];
  for (const id of tagIds) {
    const name = tagNameMap.value.get(id);
    if (name) names.push(name);
  }
  return names;
}

function openMenu(book: BookSummary, event: MouseEvent) {
  contextMenu.value = { book, x: event.clientX, y: event.clientY };
}

function closeMenu() {
  contextMenu.value.book = null;
}

function handleOpenBook(book: BookSummary) {
  closeMenu();
  emit("openBook", book.id);
}

async function handleDeleteBook(book: BookSummary) {
  closeMenu();
  const ok = await confirm(`确定将《${book.title}》移出书架吗？将同时清理本地缓存与书签，不会删除原始文件。`, {
    title: "移出书架",
    kind: "warning",
    okLabel: "移出",
    cancelLabel: "取消",
  });
  if (ok) {
    await libraryStore.removeBook(book);
  }
}

async function handleDeleteTag(tag: TagItem) {
  const ok = await confirm(`确定删除标签「${tag.name}」吗？不会影响书架中的书籍。`, {
    title: "删除标签",
    kind: "warning",
    okLabel: "删除",
    cancelLabel: "取消",
  });
  if (ok) {
    await libraryStore.removeTag(tag);
  }
}

async function handleDeleteGroup(name: string) {
  const ok = await confirm(
    `确定删除分组「${name}」吗？原属该分组的书籍将安全归入「未分组」，不会被删除。`,
    {
      title: "删除分组",
      kind: "warning",
      okLabel: "删除分组",
      cancelLabel: "取消",
    },
  );
  if (ok) {
    await libraryStore.removeGroup(name);
  }
}

function handleToggleBatch() {
  if (lib.batchMode) {
    libraryStore.exitBatchMode();
  } else {
    libraryStore.enterBatchMode();
  }
}

async function handleBatchMoveGroup(groupName: string) {
  await libraryStore.moveBooksToGroup([...lib.selectedBookIds], groupName);
}

async function handleConfirmBatchDelete(deleteLocalCache: boolean) {
  if (batchDeleting.value) return;
  batchDeleting.value = true;
  try {
    await libraryStore.batchRemoveSelected(deleteLocalCache);
    batchDeleteOpen.value = false;
  } finally {
    batchDeleting.value = false;
  }
}

function handleLibraryKeyDown(event: KeyboardEvent) {
  if (event.key === "Escape" && mobileMenuOpen.value) {
    mobileMenuOpen.value = false;
    return;
  }
  if (
    event.key === "Escape" &&
    lib.batchMode &&
    !batchDeleteOpen.value &&
    !settingsOpen.value &&
    !searchDialogOpen.value &&
    !statsOpen.value &&
    !editingBookId.value &&
    !purifyTarget.value
  ) {
    libraryStore.exitBatchMode();
  }
}

onMounted(() => {
  syncNarrowViewport();
  void libraryStore.refreshAll();
  window.addEventListener("keydown", handleLibraryKeyDown);
  window.addEventListener("resize", syncNarrowViewport, { passive: true });
});

onBeforeUnmount(() => {
  if (searchTimer !== null) {
    window.clearTimeout(searchTimer);
  }
  window.removeEventListener("keydown", handleLibraryKeyDown);
  window.removeEventListener("resize", syncNarrowViewport);
});
</script>

<template>
  <div class="library-page">
    <div class="library-scroll-host">
      <div class="library-sticky-chrome">
        <TitleBar title="QuietRead" glass mobile-stack-center>
          <template #left>
            <div class="library-brand-row" data-tauri-drag-region>
              <button
                type="button"
                class="icon-btn mobile-menu-btn"
                title="打开菜单"
                aria-label="打开侧边栏菜单"
                @click="mobileMenuOpen = true"
              >
                <Menu :size="18" :stroke-width="1.7" />
              </button>
              <div class="library-brand" data-tauri-drag-region>
                <BookOpen :size="15" :stroke-width="1.6" class="library-brand-icon" />
                <span class="library-brand-name" data-tauri-drag-region>QuietRead</span>
              </div>
            </div>
          </template>

          <template #center>
            <div class="search-box">
              <Search :size="13.5" :stroke-width="1.7" class="search-icon" />
              <input
                v-model="searchDraft"
                type="text"
                class="search-input"
                placeholder="搜索书名或作者"
                aria-label="搜索书名或作者"
              />
              <button
                v-if="searchDraft"
                type="button"
                class="search-clear"
                aria-label="清空搜索"
                @click="clearSearch"
              >
                <X :size="12" :stroke-width="1.8" />
              </button>
            </div>
          </template>

          <template #right>
            <button
              type="button"
              class="icon-btn desktop-only-tool"
              :title="isDark ? '切换素白纸色' : '切换墨夜模式'"
              :aria-label="isDark ? '切换素白纸色' : '切换墨夜模式'"
              @click="toggleQuickTheme"
            >
              <Sun v-if="isDark" :size="15" :stroke-width="1.6" />
              <Moon v-else :size="15" :stroke-width="1.6" />
            </button>
            <button
              type="button"
              class="icon-btn desktop-only-tool"
              title="阅读统计"
              aria-label="阅读统计"
              @click="statsOpen = true"
            >
              <BarChart2 :size="15" :stroke-width="1.6" />
            </button>
            <button
              type="button"
              class="icon-btn desktop-only-tool"
              title="系统设置"
              aria-label="系统设置"
              @click="openSettingsAt('general')"
            >
              <Settings :size="15" :stroke-width="1.6" />
            </button>
            <button
              type="button"
              class="btn import-btn"
              @click="searchDialogOpen = true"
            >
              <Search :size="13" :stroke-width="1.7" />
              <span>搜书</span>
            </button>
            <button
              type="button"
              class="btn btn-primary import-btn"
              :disabled="lib.importing"
              @click="libraryStore.pickAndImportFiles()"
            >
              <FolderPlus :size="13.5" :stroke-width="1.7" />
              <span>{{ lib.importing ? "导入中…" : "导入" }}</span>
            </button>
          </template>
        </TitleBar>

        <div v-if="lib.importing" class="import-banner text-ellipsis">
          {{ importStageText }}
        </div>

        <div class="library-controls-stack">
          <ShelfGroupBar
            :groups="lib.groups"
            :active-filter="lib.groupFilter"
            :all-count="lib.allBooksCount"
            :ungrouped-count="lib.ungroupedCount"
            @select="libraryStore.setGroupFilter"
            @create-group="(name) => void libraryStore.addGroup(name)"
            @rename-group="(oldName, newName) => void libraryStore.editGroup(oldName, newName)"
            @reorder-group="(name, dir) => void libraryStore.moveGroupOrder(name, dir)"
            @delete-group="(name) => void handleDeleteGroup(name)"
          />

          <TagFilterBar
            :status="lib.statusFilter"
            :status-counts="lib.statusCounts"
            :tag-id="lib.tagIdFilter"
            :tags="lib.tags"
            :sort-by="lib.sortBy"
            :view-mode="lib.viewMode"
            :batch-mode="lib.batchMode"
            @update:status="
              (val) => {
                lib.statusFilter = val;
                void libraryStore.fetchBooks();
              }
            "
            @update:tag-id="
              (val) => {
                lib.tagIdFilter = val;
                void libraryStore.fetchBooks();
              }
            "
            @update:sort-by="
              (val) => {
                lib.sortBy = val;
                void libraryStore.fetchBooks();
              }
            "
            @update:view-mode="libraryStore.setViewMode"
            @toggle-batch="handleToggleBatch"
            @create-tag="libraryStore.addTag"
            @rename-tag="(tag, name) => libraryStore.editTag(tag.id, name)"
            @delete-tag="handleDeleteTag"
          />
        </div>
      </div>

      <main class="shelf-scroll" :class="{ 'has-batch-bar': lib.batchMode }">
        <div v-if="lib.loading && lib.books.length === 0" class="empty-state">
          <p class="empty-desc">正在加载书架…</p>
        </div>

        <div v-else-if="lib.books.length === 0 && !hasActiveFilter" class="empty-state">
          <BookOpen :size="32" :stroke-width="1.3" class="empty-icon" />
          <h2 class="empty-title">书架尚空</h2>
          <p class="empty-desc">{{ emptyShelfDesc }}</p>
          <button
            type="button"
            class="btn btn-primary empty-action"
            :disabled="lib.importing"
            @click="libraryStore.pickAndImportFiles()"
          >
            <Upload :size="14" :stroke-width="1.6" />
            <span>导入本地书籍</span>
          </button>
        </div>

        <div v-else-if="lib.books.length === 0" class="empty-state">
          <p class="empty-title">没有符合条件的书籍</p>
          <button type="button" class="btn empty-action" @click="resetFilters">清除筛选条件</button>
        </div>

        <div v-else-if="lib.viewMode === 'grid'" class="shelf-grid">
          <BookCard
            v-for="book in lib.books"
            :key="book.id"
            :book="book"
            view-mode="grid"
            :tag-names="resolveTagNames(book.tagIds)"
            :batch-mode="lib.batchMode"
            :selected="selectedSet.has(book.id)"
            @open="handleOpenBook"
            @menu="openMenu"
            @toggle-select="(b, shift) => libraryStore.toggleSelectBook(b.id, shift)"
          />
        </div>

        <div v-else class="shelf-list">
          <BookCard
            v-for="book in lib.books"
            :key="book.id"
            :book="book"
            view-mode="list"
            :tag-names="resolveTagNames(book.tagIds)"
            :batch-mode="lib.batchMode"
            :selected="selectedSet.has(book.id)"
            @open="handleOpenBook"
            @menu="openMenu"
            @toggle-select="(b, shift) => libraryStore.toggleSelectBook(b.id, shift)"
          />
        </div>
      </main>
    </div>

    <BatchActionBar
      v-if="lib.batchMode"
      :selected-count="lib.selectedBookIds.length"
      :visible-count="lib.books.length"
      :groups="lib.groups"
      @select-all="libraryStore.selectAllVisible()"
      @clear-selection="libraryStore.clearSelection()"
      @move-to-group="(g) => void handleBatchMoveGroup(g)"
      @mark-finished="void libraryStore.batchMarkStatus('finished')"
      @mark-unread="void libraryStore.batchMarkStatus('unread')"
      @remove="batchDeleteOpen = true"
      @exit="libraryStore.exitBatchMode()"
    />

    <BookContextMenu
      :book="contextMenu.book"
      :groups="lib.groups"
      :x="contextMenu.x"
      :y="contextMenu.y"
      @close="closeMenu"
      @open="handleOpenBook"
      @toggle-pin="
        (book) => {
          closeMenu();
          void libraryStore.togglePin(book);
        }
      "
      @edit="
        (book) => {
          closeMenu();
          editingBookId = book.id;
        }
      "
      @move-group="
        (book, groupName) => {
          closeMenu();
          void libraryStore.moveBooksToGroup([book.id], groupName);
        }
      "
      @start-batch="
        (book) => {
          closeMenu();
          libraryStore.enterBatchMode(book.id);
        }
      "
      @update-serial="
        (book) => {
          closeMenu();
          void providerStore.updateSerialBook(book);
        }
      "
      @reparse="
        (book) => {
          closeMenu();
          void libraryStore.reparse(book);
        }
      "
      @purify="
        (book) => {
          closeMenu();
          purifyTarget = { id: book.id, title: book.title };
        }
      "
      @reveal="
        (book) => {
          closeMenu();
          void libraryStore.revealInExplorer(book);
        }
      "
      @delete="handleDeleteBook"
    />

    <BookMetaDialog
      :book-id="editingBookId"
      :tags="lib.tags"
      :groups="lib.groups"
      @close="editingBookId = null"
      @saved="void libraryStore.refreshAll()"
    />

    <BatchDeleteDialog
      :open="batchDeleteOpen"
      :count="lib.selectedBookIds.length"
      :busy="batchDeleting"
      @close="batchDeleteOpen = false"
      @confirm="(deleteCache) => void handleConfirmBatchDelete(deleteCache)"
    />

    <PurifyRuleDrawer
      :open="purifyTarget !== null"
      :book-id="purifyTarget?.id ?? null"
      :book-title="purifyTarget?.title"
      @close="purifyTarget = null"
      @applied="void libraryStore.fetchBooks()"
    />

    <BookSearchDialog
      :open="searchDialogOpen"
      :suspended="settingsOpen || statsOpen"
      @close="searchDialogOpen = false"
      @open-settings="openSettingsAt('sources')"
      @open-book="(bookId) => emit('openBook', bookId)"
    />

    <ReadingStatsDialog :open="statsOpen" @close="statsOpen = false" />

    <SystemSettingsDialog
      :open="settingsOpen"
      :initial-tab="settingsInitialTab"
      @close="settingsOpen = false"
      @restored="void libraryStore.refreshAll()"
    />

    <DrawerShell
      :open="mobileMenuOpen"
      title="QuietRead"
      side="left"
      :width="280"
      @close="mobileMenuOpen = false"
    >
      <div class="mobile-nav-body">
        <div class="mobile-nav-section">
          <p class="mobile-nav-heading">常用功能</p>
          <button
            type="button"
            class="mobile-nav-item"
            @click="
              toggleQuickTheme();
              mobileMenuOpen = false;
            "
          >
            <Sun v-if="isDark" :size="16" :stroke-width="1.6" />
            <Moon v-else :size="16" :stroke-width="1.6" />
            <span>{{ isDark ? "切换为素白纸色" : "切换为墨夜模式" }}</span>
          </button>
          <button
            type="button"
            class="mobile-nav-item"
            @click="
              mobileMenuOpen = false;
              statsOpen = true;
            "
          >
            <BarChart2 :size="16" :stroke-width="1.6" />
            <span>阅读统计</span>
          </button>
          <button
            type="button"
            class="mobile-nav-item"
            @click="
              mobileMenuOpen = false;
              handleToggleBatch();
            "
          >
            <CheckSquare :size="16" :stroke-width="1.6" />
            <span>{{ lib.batchMode ? "退出批量整理" : "批量整理书架" }}</span>
          </button>
          <button
            type="button"
            class="mobile-nav-item"
            @click="
              mobileMenuOpen = false;
              openSettingsAt('general');
            "
          >
            <Settings :size="16" :stroke-width="1.6" />
            <span>系统设置</span>
          </button>
        </div>

        <div class="mobile-nav-section">
          <p class="mobile-nav-heading">书架分组</p>
          <button
            type="button"
            class="mobile-nav-item"
            :class="{ 'is-active': lib.groupFilter.mode === 'all' }"
            @click="selectGroupFromDrawer({ mode: 'all' })"
          >
            <BookOpen :size="15.5" :stroke-width="1.6" />
            <span class="mobile-nav-label text-ellipsis">全部书籍</span>
            <span class="mobile-nav-count tabular-nums">{{ lib.allBooksCount }}</span>
          </button>
          <button
            v-for="group in lib.groups"
            :key="group.name"
            type="button"
            class="mobile-nav-item"
            :class="{
              'is-active': lib.groupFilter.mode === 'group' && lib.groupFilter.name === group.name,
            }"
            @click="selectGroupFromDrawer({ mode: 'group', name: group.name })"
          >
            <Folder :size="15.5" :stroke-width="1.6" />
            <span class="mobile-nav-label text-ellipsis">{{ group.name }}</span>
            <span class="mobile-nav-count tabular-nums">{{ group.bookCount }}</span>
          </button>
          <button
            type="button"
            class="mobile-nav-item"
            :class="{ 'is-active': lib.groupFilter.mode === 'ungrouped' }"
            @click="selectGroupFromDrawer({ mode: 'ungrouped' })"
          >
            <Folder :size="15.5" :stroke-width="1.6" />
            <span class="mobile-nav-label text-ellipsis">未分组</span>
            <span class="mobile-nav-count tabular-nums">{{ lib.ungroupedCount }}</span>
          </button>
        </div>
      </div>
    </DrawerShell>
  </div>
</template>

<style scoped>
.library-page {
  position: relative;
  display: flex;
  flex-direction: column;
  width: 100%;
  height: 100%;
  min-height: 0;
  background-color: var(--bg-page);
}

.library-scroll-host {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  display: flex;
  flex-direction: column;
}

.library-scroll-host::-webkit-scrollbar-track {
  margin-top: var(--titlebar-height);
}

.library-sticky-chrome {
  position: sticky;
  top: 0;
  z-index: var(--z-sticky);
  padding-top: var(--safe-top);
  background-color: var(--glass-bg);
  backdrop-filter: var(--glass-filter);
  -webkit-backdrop-filter: var(--glass-filter);
  border-bottom: 1px solid var(--glass-border);
  box-shadow: 0 1px 0 var(--glass-border);
  flex-shrink: 0;
}

.library-brand-row {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.mobile-menu-btn {
  display: none;
  flex-shrink: 0;
  width: 34px;
  height: 34px;
  border-radius: var(--radius-sm);
}

.library-brand {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--text-primary);
  font-size: 13.5px;
  font-weight: 600;
  letter-spacing: -0.01em;
  white-space: nowrap;
  flex-shrink: 0;
}

.library-brand-icon {
  flex-shrink: 0;
}

.library-brand-name {
  line-height: 1;
  white-space: nowrap;
}

.library-controls-stack {
  display: flex;
  flex-direction: column;
}

.search-box {
  position: relative;
  display: flex;
  align-items: center;
  width: 280px;
  max-width: 34vw;
}

.search-icon {
  position: absolute;
  left: 11px;
  color: var(--text-muted);
  pointer-events: none;
}

.search-input {
  width: 100%;
  height: 29px;
  padding: 0 28px 0 31px;
  border-radius: var(--radius-pill);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-surface);
  font-size: 12.5px;
  color: var(--text-primary);
  transition:
    border-color var(--transition-fast),
    background-color var(--transition-fast),
    box-shadow var(--transition-fast);
}

.search-input::placeholder {
  color: var(--text-muted);
}

.search-input:focus {
  outline: none;
  background-color: var(--bg-elevated);
  border-color: var(--accent);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.search-clear {
  position: absolute;
  right: 6px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 18px;
  height: 18px;
  border-radius: var(--radius-pill);
  color: var(--text-muted);
  transition: background-color var(--transition-fast), color var(--transition-fast);
}

.search-clear:hover {
  background-color: var(--bg-hover);
  color: var(--text-primary);
}

.import-btn {
  height: 28px;
  padding: 0 12px;
  border-radius: var(--radius-pill);
  font-size: 12.5px;
  white-space: nowrap;
  flex-shrink: 0;
}

.import-banner {
  padding: 5px 32px;
  border-top: 1px solid var(--border-subtle);
  background-color: var(--accent-soft);
  font-size: 12px;
  color: var(--accent);
  font-variant-numeric: tabular-nums;
  flex-shrink: 0;
}

.shelf-scroll {
  flex: 1;
  padding: 26px calc(32px + var(--safe-right)) calc(48px + var(--safe-bottom))
    calc(32px + var(--safe-left));
}

.shelf-scroll.has-batch-bar {
  padding-bottom: calc(96px + var(--safe-bottom));
}

.shelf-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(140px, 1fr));
  align-items: stretch;
  gap: 32px 26px;
  max-width: 1240px;
  margin: 0 auto;
}

.shelf-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
  max-width: 960px;
  margin: 0 auto;
}

.empty-state {
  height: 100%;
  min-height: 320px;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 10px;
  text-align: center;
}

.empty-icon {
  color: var(--text-muted);
  margin-bottom: 4px;
}

.empty-title {
  margin: 0;
  font-family: var(--font-reader-default);
  font-size: 18px;
  font-weight: 500;
  color: var(--text-primary);
}

.empty-desc {
  margin: 0;
  font-size: 13px;
  color: var(--text-secondary);
}

.empty-action {
  margin-top: 8px;
  border-radius: var(--radius-pill);
  padding: 0 18px;
}

.mobile-nav-body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 12px;
  display: flex;
  flex-direction: column;
  gap: 18px;
}

.mobile-nav-section {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.mobile-nav-heading {
  margin: 0 0 4px;
  padding: 0 10px;
  font-size: 11.5px;
  font-weight: 600;
  color: var(--text-muted);
  letter-spacing: 0.02em;
}

.mobile-nav-item {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  min-height: 40px;
  padding: 0 12px;
  border-radius: var(--radius-sm);
  font-size: 14px;
  color: var(--text-primary);
  text-align: left;
  transition: background-color var(--transition-fast), color var(--transition-fast);
}

.mobile-nav-item:hover {
  background-color: var(--bg-hover);
}

.mobile-nav-item.is-active {
  background-color: var(--accent-soft);
  color: var(--accent);
  font-weight: 600;
}

.mobile-nav-label {
  flex: 1;
  min-width: 0;
}

.mobile-nav-count {
  font-size: 12px;
  color: var(--text-muted);
  flex-shrink: 0;
}

.mobile-nav-item.is-active .mobile-nav-count {
  color: var(--accent);
}

@media (max-width: 639px) {
  .mobile-menu-btn {
    display: inline-flex;
  }

  .desktop-only-tool {
    display: none;
  }

  .library-brand {
    font-size: 15px;
  }

  .library-brand-icon {
    display: none;
  }

  .import-btn {
    height: 32px;
    padding: 0 12px;
    font-size: 13px;
  }

  .search-box {
    width: 100%;
    max-width: none;
  }

  .search-input {
    height: 36px;
    padding: 0 34px 0 34px;
    font-size: 16px;
  }

  .search-icon {
    left: 12px;
  }

  .search-clear {
    right: 8px;
    width: 22px;
    height: 22px;
  }

  .import-banner {
    padding: 6px 14px;
  }

  .shelf-scroll {
    padding: 18px calc(14px + var(--safe-right)) calc(36px + var(--safe-bottom))
      calc(14px + var(--safe-left));
  }

  .shelf-scroll.has-batch-bar {
    padding-bottom: calc(116px + var(--safe-bottom));
  }

  .shelf-grid {
    grid-template-columns: repeat(auto-fill, minmax(104px, 1fr));
    gap: 20px 14px;
  }

  .empty-state {
    padding: 0 16px;
  }

  .empty-desc {
    max-width: 280px;
    line-height: 1.6;
  }
}
</style>
