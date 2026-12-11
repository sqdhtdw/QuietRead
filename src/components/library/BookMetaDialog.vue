<script setup lang="ts">
import { reactive, ref, watch } from "vue";
import { X } from "lucide-vue-next";
import { getBookDetail, reparseBook, updateBookMeta } from "@/api/books";
import { formatApiError } from "@/api/client";
import { setBookTags } from "@/api/tags";
import { toastStore } from "@/stores/toast";
import type { BookDetail, ReadingStatus, TagItem } from "@/types";
import { formatCharCount, formatFileSize } from "@/utils/format";

const props = defineProps<{
  bookId: string | null;
  tags: TagItem[];
}>();

const emit = defineEmits<{
  close: [];
  saved: [];
}>();

const loading = ref(false);
const saving = ref(false);
const detail = ref<BookDetail | null>(null);
const selectedTags = ref<number[]>([]);
const form = reactive<{
  title: string;
  author: string;
  description: string;
  readingStatus: ReadingStatus;
  chapterRuleOverride: string;
}>({
  title: "",
  author: "",
  description: "",
  readingStatus: "unread",
  chapterRuleOverride: "",
});

watch(
  () => props.bookId,
  async (id) => {
    if (!id) {
      detail.value = null;
      return;
    }
    loading.value = true;
    try {
      const loaded = await getBookDetail(id);
      detail.value = loaded;
      form.title = loaded.summary.title;
      form.author = loaded.summary.author;
      form.description = loaded.description;
      form.readingStatus = loaded.summary.readingStatus;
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
              <option value="finished">已读</option>
            </select>
          </label>
        </div>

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
  padding: 24px;
  background-color: var(--backdrop-dim);
}

.modal-card {
  width: 100%;
  max-width: 460px;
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
  gap: 14px;
  padding: 18px;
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
</style>
