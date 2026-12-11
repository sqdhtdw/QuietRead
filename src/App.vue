<script setup lang="ts">
import { onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import TitleBar from "@/components/layout/TitleBar.vue";

interface MinimalSettings {
  theme: string;
}

interface AppInfo {
  version: string;
}

const version = ref("0.1.0");

onMounted(async () => {
  try {
    const [settings, info] = await Promise.all([
      invoke<MinimalSettings>("get_app_settings"),
      invoke<AppInfo>("get_app_info"),
    ]);
    document.documentElement.setAttribute("data-theme", settings.theme || "paper");
    version.value = info.version;
  } finally {
    await getCurrentWindow().show();
  }
});
</script>

<template>
  <div class="app-shell">
    <TitleBar title="QuietRead" />
    <main class="placeholder">
      <h1 class="placeholder-title">QuietRead</h1>
      <p class="placeholder-subtitle">核心引擎与工程底座已就绪（v{{ version }}）</p>
    </main>
  </div>
</template>

<style scoped>
.placeholder {
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 32px;
}

.placeholder-title {
  margin: 0;
  font-family: var(--font-reader);
  font-size: 26px;
  font-weight: 500;
  letter-spacing: 0.06em;
  color: var(--text-primary);
}

.placeholder-subtitle {
  margin: 0;
  font-size: 13px;
  color: var(--text-secondary);
}
</style>
