<script setup lang="ts">
import { computed, reactive, ref, watch } from "vue";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { ImagePlus, Trash2, X } from "lucide-vue-next";
import {
  clearBookCover,
  getBookDetail,
  reparseBook,
  setBookCover,
  updateBookMeta,
} from "@/api/books";
import { formatApiError } from "@/api/client";
import { setBookTags } from "@/api/tags";
import { toastStore } from "@/stores/toast";
import type { BookDetail, ReadingStatus, ShelfGroupItem, TagItem } from "@/types";
import { coverToneIndex, formatCharCount, formatFileSize } from "@/utils/format";

const props = defineProps<{
  bookId: string | null;
  tags: TagItem[];
  groups: ShelfGroupItem[];
}>();

const emit = defineEmits<{
  close: [];
  saved: [];
}>();

const loading = ref(false);
const saving = ref(false);
const coverBusy = ref(false);
const coverImageFailed = ref(false);
const detail = ref<BookDetail | null>(null);
const selectedTags = ref<number[]>([]);
const form = reactive<{
  title: string;
  author: string;
  description: string;
  readingStatus: ReadingStatus;
  groupName: string;
  chapterRuleOverride: string;
}>({
  title: "",
  author: "",
  description: "",
  readingStatus: "unread",
  groupName: "",
  chapterRuleOverride: "",
});

const hasCover = computed(() => Boolean(detail.value?.summary.coverUrl) && !coverImageFailed.value);
const coverTone = computed(() =>
  `var(--cover-bg-${coverToneIndex(form.title || detail.value?.summary.title || "")})`,
);

watch(
  () => props.bookId,
  async (id) => {
    if (!id) {
      detail.value = null;
      return;
    }
    loading.value = true;
    coverImageFailed.value = false;
    try {
      const loaded = await getBookDetail(id);
      detail.value = loaded;
      form.title = loaded.summary.title;
      form.author = loaded.summary.author;
      form.description = loaded.description;
      form.readingStatus = loaded.summary.readingStatus;
      form.groupName = loaded.summary.groupName || "";
      form.chapterRuleOverride = loaded.chapterRuleOverride ?? "";
      selectedTags.value = [...loaded.summary.tagIds];
    } catch (err) {
      toastStore.error(formatApiError(err, "加载书籍详情失败"));
      emit("close");
    } finally {
      loading.value = false;
    }
  },
  { immediate: true },
);

async function handlePickCover() {
  if (!detail.value || coverBusy.value) return;
  try {
    const selected = await openDialog({
      title: "选择自定义书籍封面图片",
      multiple: false,
      directory: false,
      filters: [{ name: "封面图片", extensions: ["png", "jpg", "jpeg", "webp"] }],
    });
    if (!selected || Array.isArray(selected)) return;
    coverBusy.value = true;
    const updated = await setBookCover(detail.value.summary.id, selected);
    detail.value = updated;
    coverImageFailed.value = false;
    emit("saved");
    toastStore.success("书籍封面已更新");
  } catch (err) {
    toastStore.error(formatApiError(err, "设置自定义封面失败"));
  } finally {
    coverBusy.value = false;
  }
}

async function handleClearCover() {
  if (!detail.value || coverBusy.value || !detail.value.summary.coverUrl) return;
  coverBusy.value = true;
  try {
    const updated = await clearBookCover(detail.value.summary.id);
    detail.value = updated;
    coverImageFailed.value = false;
    emit("saved");
    toastStore.info("已恢复默认纸质封面");
  } catch (err) {
    toastStore.error(formatApiError(err, "清除封面失败"));
  } finally {
    coverBusy.value = false;
  }
}

function toggleTag(tagId: number) {
  const idx = selectedTags.value.indexOf(tagId);
  if (idx === -1) {
    selectedTags.value.push(tagId);
  } else {
    selectedTags.value.splice(idx, 1);
  }
}

async function handleSave(andReparse: boolean) {
  if (!detail.value || saving.value) return;
  const trimmedTitle = form.title.trim();
  if (!trimmedTitle) {
    toastStore.error("书名不能为空");
    return;
  }
  saving.value = true;
  try {
    const id = detail.value.summary.id;
    await updateBookMeta(id, {
      title: trimmedTitle,
      author: form.author.trim(),
      description: form.description.trim(),
      readingStatus: form.readingStatus,
      groupName: form.groupName,
      chapterRuleOverride: form.chapterRuleOverride.trim() || null,
    });
    await setBookTags(id, selectedTags.value);
    if (andReparse) {
      const res = await reparseBook(id);
      toastStore.success(
        res.notice ?? `已保存并重新解析（共 ${res.book.summary.totalChapters} 章）`,
      );
    } else {
      toastStore.success("书籍信息已更新");
    }
    emit("saved");
    emit("close");
  } catch (err) {
    toastStore.error(formatApiError(err, "保存失败"));
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <div v-if="bookId" class="modal-backdrop" @click.self="emit('close')">
    <section class="modal-card" role="dialog" aria-modal="true" aria-label="编辑书籍信息">
      <header class="modal-header">
        <h2 class="modal-title">书籍信息</h2>
        <button type="button" class="icon-btn" aria-label="关闭" @click="emit('close')">
          <X :size="15" :stroke-width="1.6" />
        </button>
      </header>

      <div v-if="loading" class="modal-loading">正在读取信息…</div>

      <form v-else-if="detail" class="modal-body" @submit.prevent="handleSave(false)">
        <div class="cover-editor-row">
          <div class="cover-preview" :style="hasCover ? undefined : { backgroundColor: coverTone }">
            <img
              v-if="hasCover"
              :src="detail.summary.coverUrl!"
              :alt="form.title"
              class="cover-preview-img"
              @error="coverImageFailed = true"
            />
            <span v-else class="cover-preview-char">
              {{ (form.title || detail.summary.title).slice(0, 1) }}
            </span>
          </div>
          <div class="cover-editor-info">
            <span class="field-label">自定义封面</span>
            <p class="cover-hint">支持 PNG、JPG、WebP（≤ 20 MiB），自动等比缩放至宽 360px。</p>
            <div class="cover-editor-actions">
              <button
                type="button"
                class="btn cover-btn"
                :disabled="coverBusy || saving"
                @click="void handlePickCover()"
              >
                <ImagePlus :size="13" :stroke-width="1.6" />
                <span>{{ coverBusy ? "处理中…" : "更换封面" }}</span>
              </button>
              <button
                v-if="detail.summary.coverUrl"
                type="button"
                class="btn cover-btn"
                :disabled="coverBusy || saving"
                @click="void handleClearCover()"
              >
                <Trash2 :size="13" :stroke-width="1.6" />
                <span>移除封面</span>
              </button>
            </div>
          </div>
        </div>

        <label class="field">
          <span class="field-label">书名</span>
          <input v-model="form.title" class="field-input" maxlength="120" required />
        </label>

        <div class="field-row">
          <label class="field">
            <span class="field-label">作者</span>
            <input v-model="form.author" class="field-input" maxlength="60" placeholder="可选" />
          </label>
          <label class="field field-status">
            <span class="field-label">阅读状态</span>
            <select v-model="form.readingStatus" class="field-input">
              <option value="unread">未读</option>
              <option value="reading">在读</option>
              <option value="finished">已读完</option>
            </select>
          </label>
        </div>

        <label class="field">
          <span class="field-label">所属分组</span>
          <select v-model="form.groupName" class="field-input">
            <option value="">未分组</option>
            <option v-for="g in groups" :key="g.name" :value="g.name">
              {{ g.name }}
            </option>
          </select>
        </label>

        <label class="field">
          <span class="field-label">简介</span>
          <textarea v-model="form.description" class="field-textarea" rows="3" placeholder="可选" />
        </label>

        <div v-if="tags.length > 0" class="field">
          <span class="field-label">分类标签</span>
          <div class="tag-picker">
            <button
              v-for="tag in tags"
              :key="tag.id"
              type="button"
              class="tag-option"
              :class="{ 'is-selected': selectedTags.includes(tag.id) }"
              @click="toggleTag(tag.id)"
            >
              {{ tag.name }}
            </button>
          </div>
        </div>

        <label v-if="detail.summary.format === 'txt'" class="field">
          <span class="field-label">自定义分章正则（留空使用默认规则）</span>
          <input
            v-model="form.chapterRuleOverride"
            class="field-input field-mono"
            placeholder="例如：^第[0-9]+章\s+.*$"
          />
        </label>

        <div class="file-facts">
          <span>格式：{{ detail.summary.format.toUpperCase() }}</span>
          <span>编码：{{ detail.sourceEncoding }}</span>
          <span>大小：{{ formatFileSize(detail.fileSize) }}</span>
          <span>字数：{{ formatCharCount(detail.summary.totalChars) }}</span>
        </div>

        <footer class="modal-footer">
          <button type="button" class="btn" :disabled="saving" @click="emit('close')">取消</button>
          <button
            v-if="detail.summary.format === 'txt'"
            type="button"
            class="btn"
            :disabled="saving"
            @click="handleSave(true)"
          >
            保存并重切目录
          </button>
          <button type="submit" class="btn btn-primary" :disabled="saving">
            {{ saving ? "保存中…" : "保存" }}
          </button>
        </footer>
      </form>
    </section>
  </div>
</template>

<style scoped>
.modal-backdrop {
  position: fixed;
  inset: 0;
  z-index: 70;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: calc(20px + var(--safe-top)) calc(16px + var(--safe-right))
    calc(20px + var(--safe-bottom)) calc(16px + var(--safe-left));
  background-color: var(--backdrop-dim);
}

.modal-card {
  width: 100%;
  max-width: 480px;
  max-height: calc(100dvh - 40px - var(--safe-top) - var(--safe-bottom));
  display: flex;
  flex-direction: column;
  border-radius: var(--radius-md);
  border: 1px solid var(--border-strong);
  background-color: var(--bg-elevated);
  box-shadow: var(--shadow-subtle);
  overflow: hidden;
}

.modal-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  height: 44px;
  padding: 0 10px 0 18px;
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.modal-title {
  margin: 0;
  font-size: 14px;
  font-weight: 500;
}

.modal-loading {
  padding: 40px 18px;
  text-align: center;
  font-size: 13px;
  color: var(--text-secondary);
}

.modal-body {
  display: flex;
  flex-direction: column;
  gap: 13px;
  padding: 16px 18px 18px;
  overflow-y: auto;
}

.cover-editor-row {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 10px 12px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
}

.cover-preview {
  width: 58px;
  height: 78px;
  border-radius: 3px;
  border: 1px solid var(--border-subtle);
  overflow: hidden;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
}

.cover-preview-img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.cover-preview-char {
  font-family: var(--font-reader-default);
  font-size: 20px;
  color: var(--cover-ink);
}

.cover-editor-info {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.cover-hint {
  margin: 0;
  font-size: 11.5px;
  line-height: 1.45;
  color: var(--text-muted);
}

.cover-editor-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}

.cover-btn {
  height: 26px;
  padding: 0 9px;
  font-size: 12px;
}

.field-row {
  display: flex;
  gap: 12px;
}

.field {
  display: flex;
  flex-direction: column;
  gap: 6px;
  flex: 1;
  min-width: 0;
}

.field-status {
  flex: 0 0 124px;
}

.field-label {
  font-size: 12px;
  color: var(--text-secondary);
}

.field-input,
.field-textarea {
  width: 100%;
  padding: 7px 10px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-size: 13px;
}

.field-textarea {
  resize: vertical;
  min-height: 68px;
  line-height: 1.5;
}

.field-mono {
  font-family: Consolas, "Cascadia Mono", monospace;
  font-size: 12px;
}

.tag-picker {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.tag-option {
  height: 26px;
  padding: 0 10px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  font-size: 12px;
  color: var(--text-secondary);
}

.tag-option.is-selected {
  border-color: var(--accent);
  background-color: var(--bg-active);
  color: var(--text-primary);
  font-weight: 500;
}

.file-facts {
  display: flex;
  flex-wrap: wrap;
  gap: 8px 16px;
  padding-top: 8px;
  border-top: 1px solid var(--border-subtle);
  font-size: 11.5px;
  color: var(--text-muted);
}

.modal-footer {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 8px;
  padding-top: 4px;
}

@media (max-width: 639px) {
  .field-row {
    flex-direction: column;
  }

  .field-status {
    flex: 1 1 auto;
  }

  .modal-footer {
    flex-wrap: wrap;
  }
}
</style>
