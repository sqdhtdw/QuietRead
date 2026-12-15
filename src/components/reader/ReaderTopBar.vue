<script setup lang="ts">
import {
  ArrowLeft,
  Bookmark,
  Filter,
  Headphones,
  List,
  MessageSquareText,
  Pause,
  PictureInPicture2,
  Pin,
  PinOff,
  Play,
  Search,
  Type,
} from "lucide-vue-next";
import TitleBar from "@/components/layout/TitleBar.vue";
import type { ReaderDrawer } from "@/stores/reader";
import { isDesktopPlatform } from "@/utils/platform";

defineProps<{
  bookTitle: string;
  chapterTitle: string;
  activeDrawer: ReaderDrawer;
  alwaysOnTop: boolean;
  ttsActive: boolean;
  autoReadActive: boolean;
  autoReadPaused: boolean;
}>();

const showDesktopActions = isDesktopPlatform();

const emit = defineEmits<{
  back: [];
  toggleDrawer: [drawer: Exclude<ReaderDrawer, null>];
  togglePin: [];
  toggleTts: [];
  toggleAutoRead: [];
  toggleMini: [];
}>();
</script>

<template>
  <TitleBar glass>
    <template #left>
      <div class="reader-left" data-tauri-drag-region>
        <button
          type="button"
          class="icon-btn back-btn"
          title="返回书架"
          aria-label="返回书架"
          @click="emit('back')"
        >
          <ArrowLeft :size="15" :stroke-width="1.6" />
        </button>
        <span class="reader-book-title text-ellipsis" data-tauri-drag-region>{{ bookTitle }}</span>
        <span v-if="chapterTitle" class="reader-sep" data-tauri-drag-region>/</span>
        <span v-if="chapterTitle" class="reader-chapter-title text-ellipsis" data-tauri-drag-region>
          {{ chapterTitle }}
        </span>
      </div>
    </template>

    <template #right>
      <button
        type="button"
        class="icon-btn"
        :class="{ 'is-active': activeDrawer === 'toc' }"
        title="目录 (Ctrl+T)"
        aria-label="目录"
        @click="emit('toggleDrawer', 'toc')"
      >
        <List :size="15" :stroke-width="1.6" />
      </button>
      <button
        type="button"
        class="icon-btn"
        :class="{ 'is-active': activeDrawer === 'bookmark' }"
        title="书签 (Ctrl+B 添加)"
        aria-label="书签"
        @click="emit('toggleDrawer', 'bookmark')"
      >
        <Bookmark :size="15" :stroke-width="1.6" />
      </button>
      <button
        type="button"
        class="icon-btn"
        :class="{ 'is-active': activeDrawer === 'search' }"
        title="书内搜索 (Ctrl+F)"
        aria-label="书内搜索"
        @click="emit('toggleDrawer', 'search')"
      >
        <Search :size="15" :stroke-width="1.6" />
      </button>
      <button
        type="button"
        class="icon-btn"
        :class="{ 'is-active': activeDrawer === 'appearance' }"
        title="排版与主题 (Ctrl+,)"
        aria-label="排版与主题"
        @click="emit('toggleDrawer', 'appearance')"
      >
        <Type :size="15" :stroke-width="1.6" />
      </button>
      <button
        type="button"
        class="icon-btn"
        :class="{ 'is-active': activeDrawer === 'purify' }"
        title="广告净化规则"
        aria-label="广告净化规则"
        @click="emit('toggleDrawer', 'purify')"
      >
        <Filter :size="14" :stroke-width="1.6" />
      </button>
      <button
        type="button"
        class="icon-btn"
        :class="{ 'is-active': activeDrawer === 'ai' }"
        title="AI 小助手 (I)"
        aria-label="AI 小助手"
        @click="emit('toggleDrawer', 'ai')"
      >
        <MessageSquareText :size="14.5" :stroke-width="1.6" />
      </button>
      <button
        type="button"
        class="icon-btn"
        :class="{ 'is-active': autoReadActive }"
        :title="autoReadActive ? (autoReadPaused ? '继续自动阅读 (A)' : '暂停自动阅读 (A)') : '自动阅读 (A)'"
        aria-label="自动阅读"
        @click="emit('toggleAutoRead')"
      >
        <Pause v-if="autoReadActive && !autoReadPaused" :size="14" :stroke-width="1.6" />
        <Play v-else :size="14" :stroke-width="1.6" />
      </button>
      <button
        type="button"
        class="icon-btn"
        :class="{ 'is-active': ttsActive }"
        :title="ttsActive ? '关闭听书' : '离线听书'"
        :aria-label="ttsActive ? '关闭听书' : '离线听书'"
        @click="emit('toggleTts')"
      >
        <Headphones :size="15" :stroke-width="1.6" />
      </button>
      <button
        v-if="showDesktopActions"
        type="button"
        class="icon-btn desktop-reader-action"
        title="摸鱼小窗 (Alt+M)"
        aria-label="摸鱼小窗"
        @click="emit('toggleMini')"
      >
        <PictureInPicture2 :size="14" :stroke-width="1.6" />
      </button>
      <button
        v-if="showDesktopActions"
        type="button"
        class="icon-btn desktop-reader-action"
        :class="{ 'is-active': alwaysOnTop }"
        :title="alwaysOnTop ? '取消置顶' : '窗口置顶'"
        :aria-label="alwaysOnTop ? '取消置顶' : '窗口置顶'"
        @click="emit('togglePin')"
      >
        <PinOff v-if="alwaysOnTop" :size="14" :stroke-width="1.6" />
        <Pin v-else :size="14" :stroke-width="1.6" />
      </button>
    </template>
  </TitleBar>
</template>

<style scoped>
.reader-left {
  display: flex;
  align-items: center;
  gap: 6px;
  flex: 1 1 auto;
  height: 100%;
  min-width: 0;
  max-width: 100%;
  margin-left: -6px;
  user-select: none;
}

.back-btn {
  flex-shrink: 0;
}

.reader-book-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
  max-width: 240px;
  flex-shrink: 1;
  user-select: none;
  cursor: default;
}

.reader-sep {
  font-size: 12px;
  color: var(--text-muted);
  flex-shrink: 0;
  user-select: none;
  cursor: default;
}

.reader-chapter-title {
  font-size: 12.5px;
  color: var(--text-secondary);
  min-width: 0;
  flex: 1 1 auto;
  user-select: none;
  cursor: default;
}

@media (max-width: 639px) {
  .reader-left {
    margin-left: 0;
    gap: 4px;
  }

  .reader-book-title {
    flex: 1 1 auto;
    min-width: 0;
    max-width: 120px;
    font-size: 13.5px;
  }

  .reader-sep,
  .reader-chapter-title,
  .desktop-reader-action {
    display: none;
  }

  :deep(.titlebar-tools .icon-btn) {
    width: 28px;
    height: 28px;
    flex-shrink: 0;
  }
}

@media (max-width: 389px) {
  :deep(.titlebar-tools .icon-btn) {
    width: 26px;
    height: 26px;
  }
}
</style>
