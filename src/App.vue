<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Upload } from "lucide-vue-next";
import { getPendingOpenFiles } from "@/api/books";
import ToastHost from "@/components/layout/ToastHost.vue";
import UpdateDialog from "@/components/settings/UpdateDialog.vue";
import { useFileDrop } from "@/composables/useFileDrop";
import { libraryStore } from "@/stores/library";
import { readerStore } from "@/stores/reader";
import { settingsStore } from "@/stores/settings";
import { updaterStore } from "@/stores/updater";
import type { ImportProgressEvent, OpenFilesEvent, TrayPinEvent } from "@/types";
import LibraryView from "@/views/LibraryView.vue";
import ReaderView from "@/views/ReaderView.vue";

const activeView = ref<"library" | "reader">("library");
const unlisteners: UnlistenFn[] = [];
let updateCheckTimer: number | null = null;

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
  const ok = await readerStore.openBook(bookId);
  if (ok) {
    activeView.value = "reader";
  }
}

function backToLibrary() {
  readerStore.closeBook();
  activeView.value = "library";
  void libraryStore.fetchBooks();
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

onMounted(async () => {
  await settingsStore.load();

  try {
    await getCurrentWindow().show();
  } catch {
    // 忽略非 Tauri 环境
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
  } catch {
    // 忽略非 Tauri 环境
  }

  try {
    const pending = await getPendingOpenFiles();
    if (pending.length > 0) {
      await handleIncomingExternalFiles(pending, true);
      return;
    }
  } catch {
    // 忽略读取待打开队列异常
  }

  const { autoRestoreLastBook, lastBookId } = settingsStore.state.data;
  if (autoRestoreLastBook && lastBookId) {
    await openBookInReader(lastBookId);
  }
});

onBeforeUnmount(() => {
  if (updateCheckTimer !== null) {
    window.clearTimeout(updateCheckTimer);
    updateCheckTimer = null;
  }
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
