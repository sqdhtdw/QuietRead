import { onBeforeUnmount, onMounted } from "vue";

interface ReaderShortcutHandlers {
  onArrowLeft: () => void;
  onArrowRight: () => void;
  onPageDown: () => void;
  onPageUp: () => void;
  onSpace: (shiftKey: boolean) => void;
  onToggleAutoRead: () => void;
  onToggleMiniWindow: () => void;
  onArrowUp: () => boolean;
  onArrowDown: () => boolean;
  onToggleToc: () => void;
  onOpenSearch: () => void;
  onToggleAppearance: () => void;
  onToggleAi: () => void;
  onAddBookmark: () => void;
  onToggleFullscreen: () => void;
  onEscape: () => void;
}

function isEditableElement(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || target.isContentEditable;
}

export function useReaderShortcuts(handlers: ReaderShortcutHandlers) {
  function handleKeyDown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      handlers.onEscape();
      return;
    }

    if (event.key === "F11") {
      event.preventDefault();
      handlers.onToggleFullscreen();
      return;
    }

    if ((event.ctrlKey || event.metaKey) && !event.altKey) {
      const key = event.key.toLowerCase();
      if (key === "f") {
        event.preventDefault();
        handlers.onOpenSearch();
        return;
      }
      if (key === "t") {
        event.preventDefault();
        handlers.onToggleToc();
        return;
      }
      if (key === ",") {
        event.preventDefault();
        handlers.onToggleAppearance();
        return;
      }
      if (key === "b") {
        event.preventDefault();
        handlers.onAddBookmark();
        return;
      }
    }

    if (event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey) {
      if ((event.code === "KeyM" || event.key.toLowerCase() === "m") && !isEditableElement(event.target)) {
        event.preventDefault();
        handlers.onToggleMiniWindow();
        return;
      }
    }

    if (event.ctrlKey || event.metaKey || event.altKey || isEditableElement(event.target)) {
      return;
    }

    if (event.key === "a" || event.key === "A") {
      if (!event.shiftKey) {
        event.preventDefault();
        handlers.onToggleAutoRead();
      }
    } else if (event.key === "i" || event.key === "I") {
      if (!event.shiftKey) {
        event.preventDefault();
        handlers.onToggleAi();
      }
    } else if (event.key === "ArrowLeft") {
      event.preventDefault();
      handlers.onArrowLeft();
    } else if (event.key === "ArrowRight") {
      event.preventDefault();
      handlers.onArrowRight();
    } else if (event.key === "PageDown") {
      event.preventDefault();
      handlers.onPageDown();
    } else if (event.key === "PageUp") {
      event.preventDefault();
      handlers.onPageUp();
    } else if (event.key === " ") {
      event.preventDefault();
      handlers.onSpace(event.shiftKey);
    } else if (event.key === "ArrowUp") {
      if (handlers.onArrowUp()) {
        event.preventDefault();
      }
    } else if (event.key === "ArrowDown") {
      if (handlers.onArrowDown()) {
        event.preventDefault();
      }
    }
  }

  onMounted(() => {
    window.addEventListener("keydown", handleKeyDown);
  });

  onBeforeUnmount(() => {
    window.removeEventListener("keydown", handleKeyDown);
  });
}
