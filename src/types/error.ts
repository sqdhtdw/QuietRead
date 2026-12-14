export interface CommandError {
  code: string;
  message: string;
}

export class ApiError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = "ApiError";
    this.code = code;
  }
}

export interface OpenFilesEvent {
  paths: string[];
}

export type ImportStage = "hashing" | "normalizing" | "indexing" | "done";

export interface ImportProgressEvent {
  current: number;
  total: number;
  fileName: string;
  stage: ImportStage;
}

export interface TrayPinEvent {
  alwaysOnTop: boolean;
}

export interface LibraryUpdatedEvent {
  bookId: string;
  title: string;
  action: "imported" | "updated" | "up_to_date" | "batch";
  totalChapters: number;
  source: "watch_folder" | "watch_scan" | "provider" | "webdav";
}
