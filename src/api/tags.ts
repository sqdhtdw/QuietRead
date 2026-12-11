import { invokeApi } from "./client";
import type { TagItem } from "@/types";

export function listTags(): Promise<TagItem[]> {
  return invokeApi<TagItem[]>("list_tags");
}

export function createTag(name: string): Promise<TagItem> {
  return invokeApi<TagItem>("create_tag", { name });
}

export function renameTag(tagId: number, name: string): Promise<TagItem> {
  return invokeApi<TagItem>("rename_tag", { tagId, name });
}

export function deleteTag(tagId: number): Promise<void> {
  return invokeApi<void>("delete_tag", { tagId });
}

export function setBookTags(bookId: string, tagIds: number[]): Promise<void> {
  return invokeApi<void>("set_book_tags", { bookId, tagIds });
}
