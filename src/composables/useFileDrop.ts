import { onBeforeUnmount, onMounted, ref } from "vue";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { isIosPlatform } from "@/utils/platform";

export function useFileDrop(onDropPaths: (paths: string[]) => void) {
  const isDragging = ref(false);
  let unlisten: (() => void) | null = null;

  onMounted(async () => {
    if (isIosPlatform()) return;
    try {
      const webview = getCurrentWebview();
      unlisten = await webview.onDragDropEvent((event) => {
        const payload = event.payload;
        if (payload.type === "enter") {
          const paths = payload.paths ?? [];
          isDragging.value = paths.length === 0 || paths.some((p) => p.trim().length > 0);
        } else if (payload.type === "over") {
          isDragging.value = true;
        } else if (payload.type === "leave") {
          isDragging.value = false;
        } else if (payload.type === "drop") {
          isDragging.value = false;
          if (payload.paths && payload.paths.length > 0) {
            onDropPaths(payload.paths);
          }
        }
      });
    } catch {
      // 非 Tauri Webview 环境下静默跳过
    }
  });

  onBeforeUnmount(() => {
    unlisten?.();
  });

  return { isDragging };
}
