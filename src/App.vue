<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Upload } from "lucide-vue-next";
import { getPendingOpenFiles } from "@/api/books";
import { isWebDavAutoSyncReady, syncWebdavNow } from "@/api/webdav";
import ToastHost from "@/components/layout/ToastHost.vue";
import UpdateDialog from "@/components/settings/UpdateDialog.vue";
import { useFileDrop } from "@/composables/useFileDrop";
import { libraryStore } from "@/stores/library";
import { providerStore } from "@/stores/provider";
import { readerStore } from "@/stores/reader";
import { settingsStore } from "@/stores/settings";
import { toastStore } from "@/stores/toast";
import { updaterStore } from "@/stores/updater";
import type {
  DownloadJob,
  ImportProgressEvent,
  LibraryUpdatedEvent,
  OpenFilesEvent,
  TrayPinEvent,
  WebDavSyncCompletedEvent,
} from "@/types";
import LibraryView from "@/views/LibraryView.vue";
import ReaderView from "@/views/ReaderView.vue";

const activeView = ref<"library" | "reader">("library");
const unlisteners: UnlistenFn[] = [];
let updateCheckTimer: number | null = null;
let webdavStartupTimer: number | null = null;
let webdavPushTimer: number | null = null;

function clearWebDavTimers() {
  if (webdavStartupTimer !== null) {
    window.clearTimeout(webdavStartupTimer);
    webdavStartupTimer = null;
  }
  if (webdavPushTimer !== null) {
    window.clearTimeout(webdavPushTimer);
    webdavPushTimer = null;
  }
}

function scheduleSilentStartupWebDavSync() {
  if (!isWebDavAutoSyncReady(settingsStore.state.data)) return;
  if (webdavStartupTimer !== null) {
    window.clearTimeout(webdavStartupTimer);
  }
  webdavStartupTimer = window.setTimeout(() => {
    webdavStartupTimer = null;
    if (!isWebDavAutoSyncReady(settingsStore.state.data)) return;
    void syncWebdavNow(true).catch(() => {
      // 启动后台静默同步遇离线或网络异常时不打扰阅读
    });
  }, 1200);
}

function scheduleDebouncedWebDavPush() {
  if (!isWebDavAutoSyncReady(settingsStore.state.data)) return;
  if (webdavPushTimer !== null) {
    window.clearTimeout(webdavPushTimer);
  }
  webdavPushTimer = window.setTimeout(() => {
    webdavPushTimer = null;
    if (!isWebDavAutoSyncReady(settingsStore.state.data)) return;
    void syncWebdavNow(true).catch(() => {
      // 后台静默推送失败忽略，下次同步自动合并
    });
  }, 1800);
}

function scheduleSilentUpdateCheck() {
  if (updateCheckTimer !== null) {
    window.clearTimeout(updateCheckTimer);
  }
  updateCheckTimer = window.setTimeout(() => {
    updateCheckTimer = null;
    void updaterStore.checkForUpdate({ silent: true });
  }, 1500);
}

async function openBookInReader(bookId: string) {
  if (webdavPushTimer !== null) {
    window.clearTimeout(webdavPushTimer);
    webdavPushTimer = null;
  }
  const ok = await readerStore.openBook(bookId);
  if (ok) {
    activeView.value = "reader";
  }
}

function backToLibrary() {
  readerStore.closeBook();
  activeView.value = "library";
  void libraryStore.fetchBooks();
  scheduleDebouncedWebDavPush();
}

async function handleIncomingExternalFiles(paths: string[], openImmediately: boolean) {
  if (paths.length === 0) return;
  const firstBookId = await libraryStore.importFromPaths(paths);
  if (openImmediately && firstBookId) {
    await openBookInReader(firstBookId);
  }
}

const { isDragging } = useFileDrop((paths) => {
  void handleIncomingExternalFiles(paths, false);
});

const SETTINGS_SHOW_TIMEOUT_MS = 3000;

async function waitForSettingsBeforeShow() {
  let timer: number | null = null;
  try {
    await Promise.race([
      settingsStore.load(),
      new Promise<void>((resolve) => {
        timer = window.setTimeout(() => {
          timer = null;
          resolve();
        }, SETTINGS_SHOW_TIMEOUT_MS);
      }),
    ]);
  } catch {
    // settingsStore.load 内部已兜底；此处防止意外异常阻断窗口显示
  } finally {
    if (timer !== null) {
      window.clearTimeout(timer);
    }
  }
}

onMounted(async () => {
  settingsStore.initSystemThemeListener();
  try {
    await waitForSettingsBeforeShow();
  } finally {
    try {
      await getCurrentWindow().show();
    } catch {
      // 忽略非 Tauri 环境
    }
  }

  scheduleSilentUpdateCheck();

  try {
    unlisteners.push(
      await listen<OpenFilesEvent>("app://open-files", (event) => {
        void handleIncomingExternalFiles(event.payload.paths ?? [], true);
      }),
    );
    unlisteners.push(
      await listen<ImportProgressEvent>("app://import-progress", (event) => {
        libraryStore.setImportProgress(event.payload);
      }),
    );
    unlisteners.push(
      await listen<TrayPinEvent>("app://tray-toggle-pin", (event) => {
        settingsStore.syncAlwaysOnTop(event.payload.alwaysOnTop);
      }),
    );
    unlisteners.push(
      await listen<{ width: number; height: number }>("app://mini-window-resized", (event) => {
        settingsStore.syncMiniWindowSize(event.payload.width, event.payload.height);
      }),
    );
    unlisteners.push(
      await listen<LibraryUpdatedEvent>("app://library-updated", (event) => {
        const payload = event.payload;
        void libraryStore.fetchBooks();
        void libraryStore.refreshExternalKeys();
        if (
          activeView.value === "reader" &&
          payload.bookId &&
          readerStore.state.book?.summary.id === payload.bookId
        ) {
          void readerStore.reloadCurrentBook();
        }
        if (payload.source !== "watch_scan") {
          if (payload.action === "imported") {
            const prefix =
              payload.source === "watch_folder"
                ? "监听目录已自动导入"
                : payload.source === "webdav"
                  ? "云同步已导入"
                  : "已下载并导入";
            toastStore.success(`${prefix}《${payload.title}》`);
          } else if (payload.action === "updated") {
            toastStore.success(`《${payload.title}》已更新连载（共 ${payload.totalChapters} 章）`);
          }
        }
      }),
    );
    unlisteners.push(
      await listen<WebDavSyncCompletedEvent>("webdav://sync-completed", (event) => {
        const payload = event.payload;
        settingsStore.syncWebDavLastSyncAt(payload.syncedAt);
        if (payload.groupsUpdated) {
          void settingsStore.load();
          void libraryStore.refreshAll();
        } else if (payload.booksImported > 0 || payload.updatedProgressBooks.length > 0) {
          void libraryStore.refreshAll();
        }
        const currentBookId = readerStore.state.book?.summary.id;
        if (activeView.value === "reader" && currentBookId) {
          const updatedCurrent = payload.updatedProgressBooks.find(
            (item) => item.bookId === currentBookId,
          );
          if (updatedCurrent) {
            void readerStore.applyRemoteProgressUpdate(updatedCurrent).then((applied) => {
              if (applied) {
                toastStore.info("已同步云端最新阅读进度");
              }
            });
          } else if (payload.annotationsUpdatedBookIds.includes(currentBookId)) {
            void readerStore.refreshCurrentAnnotations();
          }
        }
      }),
    );
    unlisteners.push(
      await listen<DownloadJob>("app://provider-job-updated", (event) => {
        providerStore.handleJobEvent(event.payload);
      }),
    );
    void providerStore.refreshJobs();
  } catch {
    // 忽略非 Tauri 环境
  }

  try {
    const pending = await getPendingOpenFiles();
    if (pending.length > 0) {
      await handleIncomingExternalFiles(pending, true);
      scheduleSilentStartupWebDavSync();
      return;
    }
  } catch {
    // 忽略读取待打开队列异常
  }

  try {
    const { autoRestoreLastBook, lastBookId } = settingsStore.state.data;
    if (autoRestoreLastBook && lastBookId) {
      await openBookInReader(lastBookId);
    }
  } catch {
    // 忽略恢复上次阅读书籍失败，保持书架可见
  }

  scheduleSilentStartupWebDavSync();
});

onBeforeUnmount(() => {
  if (updateCheckTimer !== null) {
    window.clearTimeout(updateCheckTimer);
    updateCheckTimer = null;
  }
  clearWebDavTimers();
  while (unlisteners.length > 0) {
    unlisteners.pop()?.();
  }
});
</script>

<template>
  <div class="app-shell">
    <LibraryView v-if="activeView === 'library'" @open-book="openBookInReader" />
    <ReaderView v-else @back="backToLibrary" />

    <div v-if="isDragging" class="drop-overlay" aria-live="polite">
      <div class="drop-box">
        <Upload :size="24" :stroke-width="1.4" />
        <p class="drop-title">松开鼠标导入书籍</p>
        <p class="drop-desc">支持 TXT 与 EPUB 格式</p>
      </div>
    </div>

    <UpdateDialog />

    <ToastHost />
  </div>
</template>

<style scoped>
.drop-overlay {
  position: fixed;
  inset: var(--titlebar-height) 0 0 0;
  z-index: 75;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 28px;
  background-color: var(--backdrop-dim);
  pointer-events: none;
}

.drop-box {
  width: 100%;
  height: 100%;
  border: 1.5px dashed var(--accent);
  border-radius: var(--radius-md);
  background-color: var(--bg-elevated);
  opacity: 0.96;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  color: var(--text-primary);
}

.drop-title {
  margin: 4px 0 0;
  font-family: var(--font-reader-default);
  font-size: 18px;
  font-weight: 500;
}

.drop-desc {
  margin: 0;
  font-size: 12.5px;
  color: var(--text-secondary);
}
</style>
