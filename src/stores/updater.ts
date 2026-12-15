import { reactive } from "vue";
import { restartApp } from "@/api/system";
import { checkAppUpdate, type DownloadEvent, type Update } from "@/api/updater";
import { isIosPlatform } from "@/utils/platform";
import { settingsStore } from "./settings";

const DEFAULT_RELEASE_NOTES = "包含体验优化与问题修复";

export type UpdatePhase = "available" | "downloading" | "installing" | "error";
export type ManualNoticeKind = "idle" | "muted" | "error";

const state = reactive<{
  checking: boolean;
  dialogOpen: boolean;
  phase: UpdatePhase;
  currentVersion: string;
  version: string;
  body: string;
  downloadedBytes: number;
  totalBytes: number | null;
  progressPercent: number | null;
  errorMessage: string | null;
  manualNotice: string | null;
  manualNoticeKind: ManualNoticeKind;
}>({
  checking: false,
  dialogOpen: false,
  phase: "available",
  currentVersion: "",
  version: "",
  body: DEFAULT_RELEASE_NOTES,
  downloadedBytes: 0,
  totalBytes: null,
  progressPercent: null,
  errorMessage: null,
  manualNotice: null,
  manualNoticeKind: "idle",
});

// 避免将 Tauri Update 资源对象包装进 Vue reactive Proxy
let activeUpdate: Update | null = null;

function isBusyInstalling(): boolean {
  return state.phase === "downloading" || state.phase === "installing";
}

function releaseActiveUpdate() {
  const prev = activeUpdate;
  activeUpdate = null;
  if (prev) {
    void prev.close().catch(() => {
      // 忽略资源句柄释放异常
    });
  }
}

function clearManualNotice() {
  state.manualNotice = null;
  state.manualNoticeKind = "idle";
}

async function checkForUpdate(options?: { silent?: boolean }): Promise<boolean> {
  const silent = options?.silent ?? false;

  if (isIosPlatform()) {
    if (!silent) {
      state.manualNotice = "iOS 端请前往发布页下载新版 IPA 通过侧载工具更新";
      state.manualNoticeKind = "muted";
    }
    return false;
  }

  if (isBusyInstalling()) {
    if (!silent) {
      state.dialogOpen = true;
    }
    return false;
  }
  if (state.checking) {
    return false;
  }

  if (!silent) {
    clearManualNotice();
  }
  state.checking = true;

  try {
    const update = await checkAppUpdate();
    if (!update) {
      releaseActiveUpdate();
      if (!silent) {
        state.manualNotice = "当前已是最新版本";
        state.manualNoticeKind = "muted";
      }
      return false;
    }

    const ignored = settingsStore.state.data.ignoredUpdateVersion.trim();
    const remoteVersion = update.version.trim();
    if (silent && ignored.length > 0 && remoteVersion === ignored) {
      void update.close().catch(() => {});
      return false;
    }

    releaseActiveUpdate();
    activeUpdate = update;
    state.currentVersion = update.currentVersion;
    state.version = remoteVersion;
    state.body = update.body?.trim() || DEFAULT_RELEASE_NOTES;
    state.phase = "available";
    state.downloadedBytes = 0;
    state.totalBytes = null;
    state.progressPercent = null;
    state.errorMessage = null;
    clearManualNotice();
    state.dialogOpen = true;
    return true;
  } catch {
    if (!silent) {
      state.manualNotice = "检查更新失败，请检查网络或代理设置后稍后重试";
      state.manualNoticeKind = "error";
    }
    return false;
  } finally {
    state.checking = false;
  }
}

async function installUpdate() {
  if (!activeUpdate || isBusyInstalling()) return;

  state.phase = "downloading";
  state.downloadedBytes = 0;
  state.totalBytes = null;
  state.progressPercent = 0;
  state.errorMessage = null;

  try {
    if (settingsStore.state.data.ignoredUpdateVersion !== "") {
      await settingsStore.patch({ ignoredUpdateVersion: "" }, true);
    }

    await activeUpdate.downloadAndInstall((event: DownloadEvent) => {
      if (event.event === "Started") {
        state.downloadedBytes = 0;
        const length = event.data.contentLength;
        state.totalBytes = typeof length === "number" && length > 0 ? length : null;
        state.progressPercent = state.totalBytes !== null ? 0 : null;
      } else if (event.event === "Progress") {
        state.downloadedBytes += event.data.chunkLength;
        if (state.totalBytes !== null && state.totalBytes > 0) {
          state.progressPercent = Math.min(100, Math.round((state.downloadedBytes / state.totalBytes) * 100));
        }
      } else if (event.event === "Finished") {
        state.phase = "installing";
        state.progressPercent = 100;
      }
    });

    state.phase = "installing";
    state.progressPercent = 100;
    await restartApp();
  } catch {
    state.phase = "error";
    state.errorMessage = "下载或安装更新失败，请检查网络后重试";
  }
}

async function skipCurrentVersion() {
  if (isBusyInstalling()) return;
  const targetVersion = state.version.trim();
  state.dialogOpen = false;
  releaseActiveUpdate();
  if (targetVersion) {
    await settingsStore.patch({ ignoredUpdateVersion: targetVersion });
  }
}

function dismissDialog() {
  if (isBusyInstalling()) return;
  state.dialogOpen = false;
  releaseActiveUpdate();
}

export const updaterStore = {
  state,
  isBusyInstalling,
  clearManualNotice,
  checkForUpdate,
  installUpdate,
  skipCurrentVersion,
  dismissDialog,
};
