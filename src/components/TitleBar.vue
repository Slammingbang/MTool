<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";
import { Close, FullScreen, Minus, ScaleToOriginal } from "@element-plus/icons-vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isTauriRuntime } from "../lib/tauri";

defineProps<{ moduleName?: string }>();

const isMaximized = ref(false);
let unlisten: (() => void) | undefined;

async function refreshMaximized() {
  if (!isTauriRuntime()) return;
  try {
    isMaximized.value = await getCurrentWindow().isMaximized();
  } catch {
    /* window may not exist during dev preview */
  }
}

async function minimize() {
  if (!isTauriRuntime()) return;
  await getCurrentWindow().minimize();
}

async function toggleMaximize() {
  if (!isTauriRuntime()) return;
  const win = getCurrentWindow();
  if (await win.isMaximized()) {
    await win.unmaximize();
  } else {
    await win.maximize();
  }
  await refreshMaximized();
}

async function close() {
  if (!isTauriRuntime()) return;
  await getCurrentWindow().close();
}

onMounted(async () => {
  await refreshMaximized();
  if (isTauriRuntime()) {
    unlisten = await getCurrentWindow().onResized(refreshMaximized);
  }
});

onUnmounted(() => unlisten?.());
</script>

<template>
  <header class="titlebar" data-tauri-drag-region @dblclick="toggleMaximize">
    <div class="tb-brand" data-tauri-drag-region>
      <span class="tb-logo" data-tauri-drag-region>
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M5 20V5l7 8 7-8v15" fill="none" stroke="#fff" stroke-width="4.2" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      </span>
      <span class="tb-name" data-tauri-drag-region>个人工具箱</span>
      <template v-if="moduleName">
        <span class="tb-divider" data-tauri-drag-region>·</span>
        <span class="tb-module" data-tauri-drag-region>{{ moduleName }}</span>
      </template>
    </div>
    <div class="tb-controls">
      <button class="win-btn" title="最小化" @click.stop="minimize">
        <el-icon :size="14"><Minus /></el-icon>
      </button>
      <button class="win-btn" :title="isMaximized ? '还原' : '最大化'" @click.stop="toggleMaximize">
        <el-icon :size="13">
          <ScaleToOriginal v-if="isMaximized" />
          <FullScreen v-else />
        </el-icon>
      </button>
      <button class="win-btn win-close" title="关闭" @click.stop="close">
        <el-icon :size="14"><Close /></el-icon>
      </button>
    </div>
  </header>
</template>

<style scoped>
.titlebar {
  height: var(--titlebar-h);
  flex: 0 0 var(--titlebar-h);
  display: flex;
  align-items: stretch;
  justify-content: space-between;
  background: color-mix(in srgb, var(--panel) 84%, transparent);
  border-bottom: 1px solid var(--line);
  user-select: none;
  position: relative;
  z-index: 100;
  backdrop-filter: blur(10px);
}

.tb-brand {
  display: flex;
  align-items: center;
  gap: 8px;
  padding-left: 14px;
  min-width: 0;
}

.tb-logo {
  width: 18px;
  height: 18px;
  border-radius: 6px;
  background: linear-gradient(135deg, #4b86f5, #2459d6);
  display: grid;
  place-items: center;
  box-shadow: 0 1px 3px rgba(47, 111, 237, 0.45);
}

.tb-logo svg {
  width: 12px;
  height: 12px;
  display: block;
}

.tb-name {
  font-size: 12.5px;
  font-weight: 600;
  letter-spacing: 0.02em;
  color: var(--text);
}

.tb-divider {
  color: var(--text-faint);
  font-size: 12px;
}

.tb-module {
  font-size: 12.5px;
  color: var(--text-dim);
}

.tb-controls {
  display: flex;
  align-items: stretch;
}

.win-btn {
  width: 46px;
  border: none;
  background: transparent;
  color: var(--text-dim);
  display: grid;
  place-items: center;
  cursor: pointer;
  transition: background 0.12s ease, color 0.12s ease;
}

.win-btn:hover {
  background: color-mix(in srgb, var(--text) 8%, transparent);
  color: var(--text);
}

.win-close:hover {
  background: #e5484d;
  color: #fff;
}
</style>
