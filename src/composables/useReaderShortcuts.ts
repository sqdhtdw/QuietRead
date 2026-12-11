import { onBeforeUnmount, onMounted } from "vue";

interface ReaderShortcutHandlers {
  onPrevChapter: () => void;
  onNextChapter: () => void;
  onPageDown: () => void;
  onPageUp: () => void;
  onToggleToc: () => void;
  onOpenSearch: () => void;
  onToggleAppearance: () => void;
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

    if (event.ctrlKey || event.metaKey || event.altKey || isEditableElement(event.target)) {
      return;
    }

    if (event.key === "ArrowLeft") {
      event.preventDefault();
      handlers.onPrevChapter();
    } else if (event.key === "ArrowRight") {
      event.preventDefault();
      handlers.onNextChapter();
    } else if (event.key === "PageDown") {
      event.preventDefault();
      handlers.onPageDown();
    } else if (event.key === "PageUp") {
      event.preventDefault();
      handlers.onPageUp();
    } else if (event.key === " ") {
      event.preventDefault();
      if (event.shiftKey) {
        handlers.onPageUp();
      } else {
        handlers.onPageDown();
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
