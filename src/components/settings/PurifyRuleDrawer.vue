<script setup lang="ts">
import { computed, reactive, ref, watch } from "vue";
import { confirm } from "@tauri-apps/plugin-dialog";
import { ChevronDown, ChevronRight, Pencil, Plus, RefreshCw, Trash2 } from "lucide-vue-next";
import { formatApiError } from "@/api/client";
import {
  applyPurifyRulesToBook,
  deletePurifyRule,
  listPurifyRules,
  savePurifyRule,
  testPurifyRule,
  togglePurifyRule,
} from "@/api/purify";
import DrawerShell from "@/components/layout/DrawerShell.vue";
import { toastStore } from "@/stores/toast";
import type { PurifyRule, PurifyScope, PurifyTestResult } from "@/types";

type ScopeFilter = "all" | "global" | "book";

const props = defineProps<{
  open: boolean;
  bookId: string | null;
  bookTitle?: string;
}>();

const emit = defineEmits<{
  close: [];
  applied: [bookId: string];
}>();

const loading = ref(false);
const saving = ref(false);
const applying = ref(false);
const rules = ref<PurifyRule[]>([]);
const scopeFilter = ref<ScopeFilter>("all");

const editorOpen = ref(false);
const form = reactive<{
  id: number | null;
  name: string;
  pattern: string;
  replacement: string;
  isRegex: boolean;
  isEnabled: boolean;
  scope: PurifyScope;
  priority: number;
}>({
  id: null,
  name: "",
  pattern: "",
  replacement: "",
  isRegex: true,
  isEnabled: true,
  scope: "global",
  priority: 100,
});

const testerOpen = ref(false);
const testing = ref(false);
const testForm = reactive({
  pattern: "",
  replacement: "",
  isRegex: true,
  sampleText: "",
});
const testResult = ref<PurifyTestResult | null>(null);
const testError = ref<string | null>(null);

const filteredRules = computed(() => {
  if (scopeFilter.value === "global") {
    return rules.value.filter((r) => r.scope === "global");
  }
  if (scopeFilter.value === "book") {
    return rules.value.filter((r) => r.scope === "book" && r.bookId === props.bookId);
  }
  return rules.value;
});

async function loadRules() {
  loading.value = true;
  try {
    rules.value = await listPurifyRules(props.bookId);
  } catch (err) {
    toastStore.error(formatApiError(err, "加载净化规则失败"));
  } finally {
    loading.value = false;
  }
}

watch(
  () => [props.open, props.bookId] as const,
  ([isOpen, bid]) => {
    if (!bid && scopeFilter.value === "book") {
      scopeFilter.value = "all";
    }
    if (isOpen) {
      editorOpen.value = false;
      void loadRules();
    }
  },
);

function openCreateForm() {
  form.id = null;
  form.name = "";
  form.pattern = "";
  form.replacement = "";
  form.isRegex = true;
  form.isEnabled = true;
  form.scope = scopeFilter.value === "book" && props.bookId ? "book" : "global";
  form.priority = 100;
  editorOpen.value = true;
}

function openEditForm(rule: PurifyRule) {
  form.id = rule.id;
  form.name = rule.name;
  form.pattern = rule.pattern;
  form.replacement = rule.replacement;
  form.isRegex = rule.isRegex;
  form.isEnabled = rule.isEnabled;
  form.scope = rule.scope;
  form.priority = rule.priority;
  editorOpen.value = true;
}

function copyEditorToTester() {
  testForm.pattern = form.pattern;
  testForm.replacement = form.replacement;
  testForm.isRegex = form.isRegex;
  testerOpen.value = true;
  testResult.value = null;
  testError.value = null;
}

async function handleSaveRule() {
  const name = form.name.trim();
  if (!name) {
    toastStore.error("请输入规则名称");
    return;
  }
  if (!form.pattern) {
    toastStore.error("请输入匹配表达式");
    return;
  }
  const targetScope: PurifyScope = form.scope === "book" && props.bookId ? "book" : "global";
  saving.value = true;
  try {
    await savePurifyRule({
      id: form.id,
      name,
      pattern: form.pattern,
      replacement: form.replacement,
      isRegex: form.isRegex,
      isEnabled: form.isEnabled,
      scope: targetScope,
      bookId: targetScope === "book" ? props.bookId : null,
      priority: Number.isFinite(form.priority) ? Math.round(form.priority) : 100,
    });
    editorOpen.value = false;
    toastStore.success(form.id ? "规则已更新" : "规则已新增");
    await loadRules();
  } catch (err) {
    toastStore.error(formatApiError(err, "保存净化规则失败"));
  } finally {
    saving.value = false;
  }
}

async function handleToggleRule(rule: PurifyRule) {
  const next = !rule.isEnabled;
  rule.isEnabled = next;
  try {
    await togglePurifyRule(rule.id, next);
  } catch (err) {
    rule.isEnabled = !next;
    toastStore.error(formatApiError(err, "切换规则状态失败"));
  }
}

async function handleDeleteRule(rule: PurifyRule) {
  if (rule.isBuiltin) return;
  const ok = await confirm(`确定删除净化规则「${rule.name}」吗？`, {
    title: "删除规则",
    kind: "warning",
    okLabel: "删除",
    cancelLabel: "取消",
  });
  if (!ok) return;
  try {
    await deletePurifyRule(rule.id);
    rules.value = rules.value.filter((item) => item.id !== rule.id);
    toastStore.info(`已删除规则「${rule.name}」`);
  } catch (err) {
    toastStore.error(formatApiError(err, "删除规则失败"));
  }
}

async function handleRunTest() {
  if (!testForm.pattern) {
    testError.value = "请输入要测试的匹配表达式";
    testResult.value = null;
    return;
  }
  testing.value = true;
  testError.value = null;
  try {
    testResult.value = await testPurifyRule(
      testForm.pattern,
      testForm.replacement,
      testForm.isRegex,
      testForm.sampleText,
    );
  } catch (err) {
    testResult.value = null;
    testError.value = formatApiError(err, "试运行失败");
  } finally {
    testing.value = false;
  }
}

async function handleApplyToBook() {
  if (!props.bookId || applying.value) return;
  applying.value = true;
  try {
    const res = await applyPurifyRulesToBook(props.bookId);
    if (res.notice) {
      toastStore.info(res.notice, 4000);
    } else {
      toastStore.success(`已重新净化并更新目录（共 ${res.book.summary.totalChapters} 章）`);
    }
    emit("applied", props.bookId);
  } catch (err) {
    toastStore.error(formatApiError(err, "应用净化规则失败"));
  } finally {
    applying.value = false;
  }
}
</script>

<template>
  <DrawerShell :open="open" title="广告净化规则" side="right" :width="380" @close="emit('close')">
    <template #header-extra>
      <button
        type="button"
        class="icon-btn"
        title="新增规则"
        aria-label="新增规则"
        @click="openCreateForm"
      >
        <Plus :size="15" :stroke-width="1.6" />
      </button>
    </template>

    <div class="scope-bar">
      <button
        type="button"
        class="scope-tab"
        :class="{ 'is-active': scopeFilter === 'all' }"
        @click="scopeFilter = 'all'"
      >
        全部
      </button>
      <button
        type="button"
        class="scope-tab"
        :class="{ 'is-active': scopeFilter === 'global' }"
        @click="scopeFilter = 'global'"
      >
        全局
      </button>
      <button
        v-if="bookId"
        type="button"
        class="scope-tab"
        :class="{ 'is-active': scopeFilter === 'book' }"
        @click="scopeFilter = 'book'"
      >
        当前书籍
      </button>
    </div>

    <div class="drawer-scroll">
      <!-- 新增 / 编辑表单 -->
      <form v-if="editorOpen" class="rule-form" @submit.prevent="handleSaveRule">
        <div class="form-head">{{ form.id ? "编辑规则" : "新增规则" }}</div>

        <label class="field">
          <span class="field-label">名称</span>
          <input v-model="form.name" class="field-input" maxlength="60" placeholder="例如：过滤求票尾注" required />
        </label>

        <label class="field">
          <span class="field-label">匹配表达式</span>
          <input
            v-model="form.pattern"
            class="field-input field-mono"
            placeholder="正则表达式或纯文本"
            required
          />
        </label>

        <label class="field">
          <span class="field-label">替换为（留空表示删除）</span>
          <input v-model="form.replacement" class="field-input field-mono" placeholder="空串" />
        </label>

        <div class="form-inline-row">
          <label class="field field-compact">
            <span class="field-label">作用域</span>
            <select v-model="form.scope" class="field-input">
              <option value="global">全局</option>
              <option v-if="bookId" value="book">当前书籍</option>
            </select>
          </label>
          <label class="field field-priority">
            <span class="field-label">优先级</span>
            <input v-model.number="form.priority" type="number" class="field-input" />
          </label>
        </div>

        <div class="form-checks">
          <label class="check-item">
            <input v-model="form.isRegex" type="checkbox" />
            <span>使用正则</span>
          </label>
          <label class="check-item">
            <input v-model="form.isEnabled" type="checkbox" />
            <span>启用</span>
          </label>
          <button type="button" class="link-btn" @click="copyEditorToTester">带入试运行</button>
        </div>

        <div class="form-actions">
          <button type="button" class="btn" :disabled="saving" @click="editorOpen = false">取消</button>
          <button type="submit" class="btn btn-primary" :disabled="saving">
            {{ saving ? "保存中…" : "保存规则" }}
          </button>
        </div>
      </form>

      <!-- 规则列表 -->
      <div v-if="loading && rules.length === 0" class="list-empty">正在加载规则…</div>
      <div v-else-if="filteredRules.length === 0" class="list-empty">暂无净化规则</div>
      <div v-else class="rule-list">
        <div
          v-for="rule in filteredRules"
          :key="rule.id"
          class="rule-item"
          :class="{ 'is-disabled': !rule.isEnabled }"
        >
          <div class="rule-main">
            <div class="rule-title-row">
              <span class="rule-name text-ellipsis" :title="rule.name">{{ rule.name }}</span>
              <span class="rule-badge">{{ rule.scope === "book" ? "本书" : "全局" }}</span>
              <span v-if="rule.isBuiltin" class="rule-badge">内置</span>
              <span v-if="!rule.isRegex" class="rule-badge">文本</span>
            </div>
            <div class="rule-pattern field-mono text-ellipsis" :title="rule.pattern">
              {{ rule.pattern }}
            </div>
          </div>

          <div class="rule-actions">
            <input
              type="checkbox"
              class="rule-switch"
              :checked="rule.isEnabled"
              :aria-label="`启用或停用 ${rule.name}`"
              @change="handleToggleRule(rule)"
            />
            <button
              type="button"
              class="icon-btn rule-icon-btn"
              title="编辑规则"
              aria-label="编辑规则"
              @click="openEditForm(rule)"
            >
              <Pencil :size="13" :stroke-width="1.6" />
            </button>
            <button
              v-if="!rule.isBuiltin"
              type="button"
              class="icon-btn rule-icon-btn"
              title="删除规则"
              aria-label="删除规则"
              @click="handleDeleteRule(rule)"
            >
              <Trash2 :size="13" :stroke-width="1.6" />
            </button>
          </div>
        </div>
      </div>

      <!-- 折叠式正则试运行面板 -->
      <section class="tester-section">
        <button
          type="button"
          class="tester-toggle"
          :aria-expanded="testerOpen"
          @click="testerOpen = !testerOpen"
        >
          <ChevronDown v-if="testerOpen" :size="14" :stroke-width="1.6" />
          <ChevronRight v-else :size="14" :stroke-width="1.6" />
          <span>正则试运行</span>
        </button>

        <div v-if="testerOpen" class="tester-body">
          <input
            v-model="testForm.pattern"
            class="field-input field-mono"
            placeholder="测试表达式"
            aria-label="测试表达式"
          />
          <div class="form-inline-row">
            <input
              v-model="testForm.replacement"
              class="field-input field-mono"
              placeholder="替换为（默认空）"
              aria-label="测试替换文本"
            />
            <label class="check-item tester-regex-check">
              <input v-model="testForm.isRegex" type="checkbox" />
              <span>正则</span>
            </label>
          </div>
          <textarea
            v-model="testForm.sampleText"
            class="field-textarea"
            rows="3"
            placeholder="粘贴几行待清洗样本文本"
            aria-label="待清洗样本文本"
          />
          <div class="tester-bar">
            <span v-if="testError" class="tester-error text-ellipsis" :title="testError">
              {{ testError }}
            </span>
            <span v-else-if="testResult" class="tester-count">
              命中 {{ testResult.matchCount }} 处
            </span>
            <span v-else class="tester-hint">按行预览替换结果</span>
            <button type="button" class="btn" :disabled="testing" @click="handleRunTest">
              {{ testing ? "测试中…" : "试运行" }}
            </button>
          </div>
          <pre v-if="testResult" class="tester-output">{{ testResult.output || "（整段已清空）" }}</pre>
        </div>
      </section>
    </div>

    <footer v-if="bookId" class="drawer-footer">
      <button
        type="button"
        class="btn btn-primary apply-btn"
        :disabled="applying"
        @click="handleApplyToBook"
      >
        <RefreshCw :size="13" :stroke-width="1.6" />
        <span>
          {{ applying ? "正在重新清洗…" : `应用到当前书籍${bookTitle ? `（${bookTitle}）` : ""}` }}
        </span>
      </button>
    </footer>
  </DrawerShell>
</template>

<style scoped>
.scope-bar {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 9px 12px;
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.scope-tab {
  height: 26px;
  padding: 0 10px;
  border-radius: var(--radius-sm);
  font-size: 12.5px;
  color: var(--text-secondary);
}

.scope-tab:hover {
  background-color: var(--bg-hover);
  color: var(--text-primary);
}

.scope-tab.is-active {
  background-color: var(--bg-active);
  color: var(--text-primary);
  font-weight: 500;
}

.drawer-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
}

.rule-form {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px;
  border-bottom: 1px solid var(--border-subtle);
  background-color: var(--bg-surface);
}

.form-head {
  font-size: 12.5px;
  font-weight: 500;
  color: var(--text-primary);
}

.field {
  display: flex;
  flex-direction: column;
  gap: 4px;
  flex: 1;
  min-width: 0;
}

.field-label {
  font-size: 11.5px;
  color: var(--text-secondary);
}

.field-input,
.field-textarea {
  width: 100%;
  padding: 6px 9px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-size: 12.5px;
}

.field-textarea {
  resize: vertical;
  line-height: 1.5;
}

.field-mono {
  font-family: Consolas, "Cascadia Mono", monospace;
  font-size: 12px;
}

.form-inline-row {
  display: flex;
  align-items: flex-end;
  gap: 10px;
}

.field-compact {
  flex: 1;
}

.field-priority {
  flex: 0 0 92px;
}

.form-checks {
  display: flex;
  align-items: center;
  gap: 14px;
  font-size: 12px;
  color: var(--text-secondary);
}

.check-item {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  cursor: pointer;
  white-space: nowrap;
}

.link-btn {
  margin-left: auto;
  font-size: 12px;
  color: var(--accent);
  text-decoration: underline;
  text-underline-offset: 2px;
}

.form-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  padding-top: 2px;
}

.list-empty {
  padding: 36px 16px;
  text-align: center;
  font-size: 12.5px;
  color: var(--text-muted);
}

.rule-list {
  display: flex;
  flex-direction: column;
}

.rule-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 11px 12px 11px 14px;
  border-bottom: 1px solid var(--border-subtle);
}

.rule-item.is-disabled {
  opacity: 0.56;
}

.rule-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.rule-title-row {
  display: flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
}

.rule-name {
  font-size: 13px;
  color: var(--text-primary);
}

.rule-badge {
  flex-shrink: 0;
  padding: 0 4px;
  border-radius: 2px;
  border: 1px solid var(--border-subtle);
  font-size: 10px;
  line-height: 1.5;
  color: var(--text-muted);
}

.rule-pattern {
  font-size: 11px;
  color: var(--text-muted);
}

.rule-actions {
  display: flex;
  align-items: center;
  gap: 2px;
  flex-shrink: 0;
}

.rule-switch {
  margin-right: 4px;
  accent-color: var(--accent);
  cursor: pointer;
}

.rule-icon-btn {
  width: 26px;
  height: 26px;
}

.tester-section {
  border-top: 1px solid var(--border-subtle);
  margin-top: 8px;
}

.tester-toggle {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
  height: 38px;
  padding: 0 14px;
  font-size: 12.5px;
  color: var(--text-secondary);
}

.tester-toggle:hover {
  background-color: var(--bg-hover);
  color: var(--text-primary);
}

.tester-body {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 0 14px 14px;
}

.tester-regex-check {
  height: 31px;
  font-size: 12px;
  color: var(--text-secondary);
}

.tester-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.tester-hint,
.tester-count {
  font-size: 11.5px;
  color: var(--text-muted);
}

.tester-error {
  font-size: 11.5px;
  color: var(--danger);
  min-width: 0;
}

.tester-output {
  margin: 0;
  padding: 8px 10px;
  max-height: 132px;
  overflow: auto;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background-color: var(--bg-page);
  font-family: var(--font-ui);
  font-size: 12px;
  line-height: 1.5;
  white-space: pre-wrap;
  word-break: break-word;
  color: var(--text-primary);
  user-select: text;
}

.drawer-footer {
  padding: 12px 14px;
  border-top: 1px solid var(--border-subtle);
  background-color: var(--bg-elevated);
  flex-shrink: 0;
}

.apply-btn {
  width: 100%;
  height: 34px;
}

.apply-btn span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
