<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { useRoute, useRouter } from "vue-router";
import { invoke } from "@tauri-apps/api/core";
import { check } from "@tauri-apps/plugin-updater";
import { ElNotification } from "element-plus";
import {
  Bell,
  Document,
  DocumentCopy,
  Expand,
  Fold,
  FolderOpened,
  Menu as MenuIcon,
  Picture,
  Printer,
  Refresh,
  Setting,
} from "@element-plus/icons-vue";
import type { Component } from "vue";
import { activeModules } from "../modules";
import { useAppStore } from "../stores/app";
import UpdateDialog from "./UpdateDialog.vue";
import AnnouncementDialog from "./AnnouncementDialog.vue";

const route = useRoute();
const router = useRouter();
const app = useAppStore();

const iconMap: Record<string, Component> = {
  Printer,
  Setting,
  FolderOpened,
  Picture,
  Document,
  DocumentCopy,
  Menu: MenuIcon,
};

const mainModules = activeModules().filter((module) => module.id !== "settings");
const collapsed = computed(() => app.config.ui.sidebarCollapsed);
const activeId = computed(() => String(route.path.split("/")[1] ?? ""));
const version = ref("0.2.8");
const updateOpen = ref(false);
const announcementOpen = ref(false);
const updateHint = ref("");

async function autoCheckUpdate() {
  try {
    const update = await check({ timeout: 15000 });
    if (!update) return;
    updateHint.value = update.version;
    ElNotification({
      title: "发现新版本",
      message: `MTool v${update.version} 可更新，点左下角「检查更新」即可在软件内升级。`,
      type: "info",
      duration: 8000,
    });
    await update.close();
  } catch {
    /* 自动检查失败不打扰用户 */
  }
}

function iconOf(name: string): Component {
  return iconMap[name] ?? MenuIcon;
}

function go(id: string) {
  if (route.path !== `/${id}`) router.push(`/${id}`);
}

function toggleCollapse() {
  app.setSidebarCollapsed(!collapsed.value);
}

onMounted(async () => {
  try {
    const paths = await invoke<{ version: string }>("app_get_paths");
    version.value = paths.version;
  } catch {
    /* keep fallback */
  }
  window.setTimeout(() => void autoCheckUpdate(), 2500);
});
</script>

<template>
  <aside class="sidebar" :class="{ collapsed }">
    <div class="side-label" v-show="!collapsed">工具</div>
    <nav class="side-nav">
      <button
        v-for="m in mainModules"
        :key="m.id"
        class="nav-item"
        :class="{ active: activeId === m.id }"
        :title="m.name"
        @click="go(m.id)"
      >
        <span class="active-bar" />
        <el-icon class="nav-icon" :size="17"><component :is="iconOf(m.icon)" /></el-icon>
        <span v-show="!collapsed" class="nav-name">{{ m.name }}</span>
      </button>
    </nav>

    <div class="spacer" />

    <div class="side-foot">
      <div class="side-divider" />
      <button
        class="nav-item"
        :class="{ active: activeId === 'settings' }"
        title="设置"
        @click="go('settings')"
      >
        <span class="active-bar" />
        <el-icon class="nav-icon" :size="17"><Setting /></el-icon>
        <span v-show="!collapsed" class="nav-name">设置</span>
      </button>
      <button class="nav-item update-nav" title="检查更新" @click="updateOpen = true">
        <el-icon class="nav-icon" :size="17"><Refresh /></el-icon>
        <span v-show="!collapsed" class="nav-name">检查更新</span>
        <span v-if="updateHint" class="update-dot" />
      </button>
      <button class="nav-item" title="公告" @click="announcementOpen = true">
        <el-icon class="nav-icon" :size="17"><Bell /></el-icon>
        <span v-show="!collapsed" class="nav-name">公告</span>
      </button>
      <div class="side-divider" />
      <button class="collapse-btn" :title="collapsed ? '展开侧栏' : '收起侧栏'" @click="toggleCollapse">
        <el-icon :size="16"><Expand v-if="collapsed" /><Fold v-else /></el-icon>
        <span v-show="!collapsed">收起</span>
      </button>
      <div v-show="!collapsed" class="side-version">v{{ version }}</div>
    </div>

    <UpdateDialog v-model="updateOpen" :current-version="version" />
    <AnnouncementDialog v-model="announcementOpen" :current-version="version" />
  </aside>
</template>

<style scoped>
.sidebar {
  width: var(--sidebar-w);
  flex: 0 0 var(--sidebar-w);
  display: flex;
  flex-direction: column;
  background: color-mix(in srgb, var(--panel) 72%, var(--bg));
  border-right: 1px solid var(--line);
  padding: 14px 10px 12px;
  transition: width 0.18s ease, flex-basis 0.18s ease;
  overflow: hidden;
}

.sidebar.collapsed {
  width: var(--sidebar-w-collapsed);
  flex-basis: var(--sidebar-w-collapsed);
}

.side-label {
  font-size: 10.5px;
  font-weight: 600;
  letter-spacing: 0.14em;
  color: var(--text-faint);
  padding: 2px 10px 8px;
  text-transform: uppercase;
}

.side-nav {
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.nav-item {
  position: relative;
  height: 40px;
  border: none;
  background: transparent;
  border-radius: 9px;
  color: var(--text-dim);
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 0 11px;
  cursor: pointer;
  font-size: 13px;
  font-weight: 500;
  text-align: left;
  transition: background 0.14s ease, color 0.14s ease;
  white-space: nowrap;
}

.nav-item:hover {
  background: color-mix(in srgb, var(--text) 6%, transparent);
  color: var(--text);
}

.nav-item.active {
  background: var(--accent-weak);
  color: var(--accent);
}

.active-bar {
  position: absolute;
  left: 0;
  top: 10px;
  bottom: 10px;
  width: 3px;
  border-radius: 3px;
  background: transparent;
}

.nav-item.active .active-bar {
  background: var(--accent);
}

.nav-icon {
  flex: 0 0 auto;
}

.nav-name {
  overflow: hidden;
  text-overflow: ellipsis;
}

.update-dot {
  position: absolute;
  top: 8px;
  right: 8px;
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--danger);
  box-shadow: 0 0 0 2px var(--panel);
}

.side-foot {
  margin-top: auto;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.side-divider {
  height: 1px;
  background: var(--line);
  margin: 6px 8px;
}

.collapse-btn {
  height: 32px;
  border: none;
  background: transparent;
  color: var(--text-faint);
  border-radius: 8px;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 11px;
  cursor: pointer;
  font-size: 12px;
  margin-top: 4px;
}

.collapse-btn:hover {
  background: color-mix(in srgb, var(--text) 6%, transparent);
  color: var(--text-dim);
}

.side-version {
  font-size: 10.5px;
  color: var(--text-faint);
  padding-left: 11px;
  letter-spacing: 0.04em;
}
</style>
