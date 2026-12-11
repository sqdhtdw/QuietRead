/// <reference types="vite/client" />

interface QuietReadStartupGuard {
  report(source: string, errorLike: unknown, fatal?: boolean): void;
  markMounted(): void;
}

interface Window {
  __QUIETREAD_MOUNTED__?: boolean;
  __QUIETREAD_GUARD__?: QuietReadStartupGuard;
  __TAURI_INTERNALS__?: {
    invoke?: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
  };
}
