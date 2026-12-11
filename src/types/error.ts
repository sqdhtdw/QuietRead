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
