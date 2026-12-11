import { invoke } from "@tauri-apps/api/core";
import { ApiError, type CommandError } from "@/types";

function isCommandError(value: unknown): value is CommandError {
  return (
    typeof value === "object" &&
    value !== null &&
    "code" in value &&
    "message" in value &&
    typeof (value as CommandError).code === "string" &&
    typeof (value as CommandError).message === "string"
  );
}

export function formatApiError(err: unknown, fallback = "操作失败，请稍后重试"): string {
  if (err instanceof ApiError || err instanceof Error) {
    return err.message || fallback;
  }
  if (isCommandError(err)) {
    return err.message || fallback;
  }
  if (typeof err === "string" && err.trim().length > 0) {
    return err;
  }
  return fallback;
}

export async function invokeApi<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (err) {
    if (isCommandError(err)) {
      throw new ApiError(err.code, err.message);
    }
    throw new ApiError("UNKNOWN_ERROR", formatApiError(err));
  }
}
