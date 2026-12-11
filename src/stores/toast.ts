import { reactive } from "vue";

export type ToastKind = "info" | "success" | "error";

export interface ToastMessage {
  id: number;
  kind: ToastKind;
  text: string;
}

let nextId = 1;
const timers = new Map<number, number>();
const items = reactive<ToastMessage[]>([]);

function dismiss(id: number) {
  const timer = timers.get(id);
  if (timer !== undefined) {
    window.clearTimeout(timer);
    timers.delete(id);
  }
  const idx = items.findIndex((item) => item.id === id);
  if (idx !== -1) {
    items.splice(idx, 1);
  }
}

function push(text: string, kind: ToastKind = "info", durationMs = 2800) {
  const id = nextId++;
  items.push({ id, kind, text });
  if (items.length > 4) {
    dismiss(items[0].id);
  }
  const timer = window.setTimeout(() => dismiss(id), durationMs);
  timers.set(id, timer);
}

export const toastStore = {
  items,
  dismiss,
  info: (text: string, durationMs?: number) => push(text, "info", durationMs),
  success: (text: string, durationMs?: number) => push(text, "success", durationMs),
  error: (text: string, durationMs = 3800) => push(text, "error", durationMs),
};
