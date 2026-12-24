<script setup lang="ts">
import { onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { ElMessage, ElMessageBox } from "element-plus";
import {
  Brush,
  Check,
  Document,
  FolderOpened,
  InfoFilled,
  Monitor,
  Operation,
  Sunny,
  Moon,
} from "@element-plus/icons-vue";
import PageHeader from "../../components/PageHeader.vue";
import { useAppStore } from "../../stores/app";
import type { ThemeMode } from "../../lib/config";
import { isTauriRuntime } from "../../lib/tauri";

interface AppPaths {
  root: string;
  configPath: string;
  dataDir: string;
  logDir: string;
  version: string;
}

const app = useAppStore();
const paths = ref<AppPaths>({ root: "", configPath: "", dataDir: "", logDir: "", version: "0.1.0" });
const autostart = ref(false);
const autostartBusy = ref(false);
const changingDir = ref(false);
const cleaningLogs = ref(false);

const themes: { value: ThemeMode; label: string; icon: unknown }[] = [
  { value: "system", label: "跟随系统", icon: Monitor },
  { value: "light", label: "浅色", icon: Sunny },
  { value: "dark", label: "深色", icon: Moon },
];

async function loadPaths() {
  if (!isTauriRuntime()) return;
  try {
    paths.value = await invoke<AppPaths>("app_get_paths");
  } catch (error) {
    console.error(error);
  }
}

async function loadAutostart() {
  if (!isTauriRuntime()) return;
  try {
    autostart.value = await invoke<boolean>("app_get_autostart");
  } catch (error) {
    console.error(error);
  }
}

async function toggleAutostart(value: boolean) {
  autostartBusy.value = true;
  try {
    await invoke("app_set_autostart", { enabled: value });
    autostart.value = value;
    ElMessage.success(value ? "已设置开机自启" : "已关闭开机自启");
  } catch (error) {
    ElMessage.error(`设置开机自启失败：${String(error)}`);
    await loadAutostart();
  } finally {
    autostartBusy.value = false;
  }
}

async function openPath(path: string) {
  if (!path) return;
  try {
    await invoke("app_open_path", { path });
  } catch (error) {
    ElMessage.error(`打开失败：${String(error)}`);
  }
}

async function changeDataDir() {
  const picked = await open({
    directory: true,
    multiple: false,
    title: "选择数据目录",
    defaultPath: paths.value.root || undefined,
  });
  if (typeof picked !== "string" || !picked) return;
  changingDir.value = true;
  try {
    paths.value = await invoke<AppPaths>("app_set_data_dir", { path: picked });
    ElMessage.success("数据目录已更改，现有配置、打印历史和日志已复制到新目录");
  } catch (error) {
    ElMessage.error(`更改数据目录失败：${String(error)}`);
  } finally {
    changingDir.value = false;
  }
}

async function cleanOldLogs() {
  cleaningLogs.value = true;
  try {
    const count = await invoke<number>("app_cleanup_logs", {
      days: app.config.ui.logRetentionDays,
    });
    ElMessage.success(
      count > 0
        ? `已清理 ${count} 个超过 ${app.config.ui.logRetentionDays} 天的日志文件`
        : `没有超过 ${app.config.ui.logRetentionDays} 天的日志文件`,
    );
  } catch (error) {
    ElMessage.error(`清理日志失败：${String(error)}`);
  } finally {
    cleaningLogs.value = false;
  }
}

async function clearAllLogs() {
  try {
    await ElMessageBox.confirm("会删除全部运行日志，不影响配置和打印历史。", "清空运行日志", {
      type: "warning",
      confirmButtonText: "清空",
      cancelButtonText: "取消",
    });
  } catch {
    return;
  }
  cleaningLogs.value = true;
  try {
    const count = await invoke<number>("app_clear_logs");
    ElMessage.success(`已清空 ${count} 个日志文件`);
  } catch (error) {
    ElMessage.error(`清空日志失败：${String(error)}`);
  } finally {
    cleaningLogs.value = false;
  }
}

onMounted(async () => {
  await app.init();
  await Promise.all([loadPaths(), loadAutostart()]);
});
</script>

<template>
  <div class="page settings-page">
    <PageHeader title="设置" subtitle="外观、行为与本地数据，全部存在本机。" />

    <div class="settings-scroll">
      <section class="card setting-card">
        <div class="card-title">
          <span class="title-icon"><el-icon :size="15"><Brush /></el-icon></span>
          <h2>外观</h2>
        </div>
        <div class="theme-options">
          <button
            v-for="theme in themes"
            :key="theme.value"
            class="theme-card"
            :class="{ active: app.themeMode === theme.value }"
            @click="app.setTheme(theme.value)"
          >
            <span class="theme-preview" :class="theme.value">
              <span class="tp-side" />
              <span class="tp-main">
                <span class="tp-line" />
                <span class="tp-line short" />
              </span>
            </span>
            <span class="theme-label">
              <el-icon :size="14"><component :is="theme.icon" /></el-icon>
              {{ theme.label }}
            </span>
            <el-icon v-if="app.themeMode === theme.value" class="theme-check" :size="15"><Check /></el-icon>
          </button>
        </div>
      </section>

      <section class="card setting-card">
        <div class="card-title">
          <span class="title-icon"><el-icon :size="15"><Operation /></el-icon></span>
          <h2>行为</h2>
        </div>
        <div class="setting-row">
          <div class="setting-text">
            <b>关闭时最小化到托盘</b>
            <p>点右上角关闭后继续在托盘运行；从托盘菜单彻底退出。</p>
          </div>
          <el-switch
            :model-value="app.config.ui.closeToTray"
            @update:model-value="(value: string | number | boolean) => app.setCloseToTray(Boolean(value))"
          />
        </div>
        <div class="setting-row">
          <div class="setting-text">
            <b>开机自动启动</b>
            <p>登录 Windows 后自动在托盘启动个人工具箱。</p>
          </div>
          <el-switch
            :model-value="autostart"
            :loading="autostartBusy"
            @update:model-value="(value: string | number | boolean) => toggleAutostart(Boolean(value))"
          />
        </div>
      </section>

      <section class="card setting-card">
        <div class="card-title">
          <span class="title-icon"><el-icon :size="15"><FolderOpened /></el-icon></span>
          <h2>更新</h2>
        </div>
        <div class="setting-row">
          <div class="setting-text">
            <b>GitHub 仓库</b>
            <p>检查更新和读取公告的仓库，格式为 owner/repo。</p>
          </div>
          <el-input
            :model-value="app.config.ui.updateRepo"
            class="repo-input"
            placeholder="owner/repo"
            @update:model-value="(value: string) => { app.config.ui.updateRepo = value; app.persist(); }"
          />
        </div>
        <div class="setting-row">
          <div class="setting-text">
            <b>Gitee 镜像仓库</b>
            <p>优先用于检查更新，失败时自动回退 GitHub。</p>
          </div>
          <el-input
            :model-value="app.config.ui.updateRepoGitee"
            class="repo-input"
            placeholder="owner/repo"
            @update:model-value="(value: string) => { app.config.ui.updateRepoGitee = value; app.persist(); }"
          />
        </div>
        <p class="data-hint">检查更新优先读取 Gitee 镜像，失败时回退 GitHub Release；不会自动下载或安装。</p>
      </section>

      <section class="card setting-card">
        <div class="card-title">
          <span class="title-icon"><el-icon :size="15"><FolderOpened /></el-icon></span>
          <h2>本地数据</h2>
        </div>
        <div class="data-dir-box">
          <div class="data-dir-main">
            <span class="path-label">数据目录</span>
            <span class="data-dir-path mono" :title="paths.root">{{ paths.root }}</span>
          </div>
          <div class="data-dir-actions">
            <el-button size="small" plain @click="openPath(paths.root)">打开</el-button>
            <el-button size="small" type="primary" plain :loading="changingDir" @click="changeDataDir">
              更改目录
            </el-button>
          </div>
        </div>
        <div class="data-notes">
          <div class="data-note">
            <span class="note-name mono">config.json</span>
            <span class="note-desc">界面主题、打印偏好等设置</span>
          </div>
          <div class="data-note">
            <span class="note-name mono">data\</span>
            <span class="note-desc">打印历史等模块数据</span>
          </div>
          <div class="data-note">
            <span class="note-name mono">logs\</span>
            <span class="note-desc">运行日志，自动保留 {{ app.config.ui.logRetentionDays }} 天</span>
          </div>
        </div>
        <p class="data-hint">更改目录时会把现有配置、打印历史和日志复制到新目录，原目录保留。</p>
      </section>

      <section class="card setting-card">
        <div class="card-title">
          <span class="title-icon"><el-icon :size="15"><Document /></el-icon></span>
          <h2>运行日志</h2>
        </div>
        <div class="setting-row">
          <div class="setting-text">
            <b>自动清理天数</b>
            <p>启动时自动删除超过这个天数的运行日志，默认 7 天。</p>
          </div>
          <div class="log-retention">
            <el-input-number
              :model-value="app.config.ui.logRetentionDays"
              :min="1"
              :max="365"
              controls-position="right"
              class="days-input"
              @update:model-value="(value: number | undefined) => app.setLogRetentionDays(value ?? 7)"
            />
            <span class="log-unit">天</span>
          </div>
        </div>
        <div class="setting-row">
          <div class="setting-text">
            <b>立即清理</b>
            <p>清理过期日志，或清空全部运行日志；不会影响配置和打印历史。</p>
          </div>
          <div class="log-actions">
            <el-button size="small" :loading="cleaningLogs" @click="cleanOldLogs">清理过期</el-button>
            <el-button size="small" type="danger" plain :loading="cleaningLogs" @click="clearAllLogs">
              清空日志
            </el-button>
          </div>
        </div>
        <div class="log-path">
          <span class="path-label">日志目录</span>
          <span class="log-path-value mono" :title="paths.logDir">{{ paths.logDir }}</span>
          <el-button link type="primary" @click="openPath(paths.logDir)">打开</el-button>
        </div>
      </section>

      <section class="card setting-card about-card">
        <div class="about-mark"><span /></div>
        <div class="about-text">
          <b>个人工具箱 MTool <span class="version">v{{ paths.version }}</span></b>
          <p>单机、离线、不登录。Tauri 2 + Vue 3 + Element Plus。</p>
        </div>
        <el-icon class="about-info" :size="16"><InfoFilled /></el-icon>
      </section>
    </div>
  </div>
</template>

<style scoped>
.settings-page {
  overflow: hidden;
}

.settings-scroll {
  flex: 1;
  min-height: 0;
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding-right: 4px;
}

.setting-card {
  padding: 16px 18px;
}

.card-title {
  display: flex;
  align-items: center;
  gap: 9px;
  margin-bottom: 14px;
}

.card-title h2 {
  margin: 0;
  font-size: 14px;
  font-weight: 650;
}

.title-icon {
  width: 26px;
  height: 26px;
  border-radius: 8px;
  display: grid;
  place-items: center;
  color: var(--accent);
  background: var(--accent-weak);
}

.theme-options {
  display: flex;
  gap: 12px;
}

.theme-card {
  position: relative;
  flex: 1;
  border: 1.5px solid var(--line);
  background: transparent;
  border-radius: var(--radius);
  padding: 10px;
  cursor: pointer;
  display: flex;
  flex-direction: column;
  gap: 9px;
  transition: border-color 0.15s ease, background 0.15s ease;
}

.theme-card:hover {
  border-color: var(--line-strong);
}

.theme-card.active {
  border-color: var(--accent);
  background: var(--accent-weak);
}

.theme-preview {
  height: 72px;
  border-radius: 8px;
  border: 1px solid var(--line);
  display: flex;
  overflow: hidden;
  background: #f7f8fa;
}

.theme-preview.dark {
  background: #16181d;
  border-color: #2c3038;
}

.theme-preview.system {
  background: linear-gradient(135deg, #f7f8fa 0 50%, #16181d 50% 100%);
}

.tp-side {
  width: 26%;
  background: rgba(47, 111, 237, 0.16);
}

.theme-preview.dark .tp-side {
  background: rgba(91, 141, 245, 0.22);
}

.tp-main {
  flex: 1;
  padding: 10px;
  display: flex;
  flex-direction: column;
  gap: 7px;
}

.tp-line {
  height: 8px;
  border-radius: 4px;
  background: rgba(27, 31, 36, 0.14);
}

.tp-line.short {
  width: 62%;
}

.theme-preview.dark .tp-line {
  background: rgba(232, 234, 237, 0.18);
}

.theme-label {
  display: flex;
  align-items: center;
  gap: 5px;
  font-size: 12.5px;
  font-weight: 500;
  color: var(--text);
}

.theme-check {
  position: absolute;
  right: 10px;
  bottom: 11px;
  color: var(--accent);
}

.setting-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 20px;
  padding: 11px 2px;
  border-top: 1px solid var(--line);
}

.setting-row:first-of-type {
  border-top: none;
  padding-top: 0;
}

.setting-text b {
  font-size: 13px;
  font-weight: 600;
}

.setting-text p {
  margin: 3px 0 0;
  font-size: 12px;
  color: var(--text-faint);
}

.data-dir-box {
  display: flex;
  align-items: center;
  gap: 14px;
  background: color-mix(in srgb, var(--bg) 65%, var(--panel));
  border: 1px solid var(--line);
  border-radius: var(--radius-sm);
  padding: 12px 14px;
}

.repo-input {
  width: 260px;
}

.data-dir-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.path-label {
  font-size: 11px;
  color: var(--text-faint);
}

.data-dir-path {
  color: var(--text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.data-dir-actions {
  flex: 0 0 auto;
  display: flex;
  gap: 6px;
}

.data-notes {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin-top: 12px;
  padding: 2px 4px;
}

.data-note {
  display: flex;
  align-items: center;
  gap: 10px;
  font-size: 12px;
  color: var(--text-dim);
}

.note-name {
  flex: 0 0 92px;
  color: var(--text);
}

.note-desc {
  color: var(--text-faint);
}

.data-hint {
  margin: 12px 4px 0;
  font-size: 11.5px;
  color: var(--text-faint);
  line-height: 1.6;
}

.log-retention {
  display: flex;
  align-items: center;
  gap: 6px;
}

.days-input {
  width: 110px;
}

.log-unit {
  font-size: 12px;
  color: var(--text-dim);
}

.log-actions {
  display: flex;
  gap: 6px;
}

.log-path {
  display: flex;
  align-items: center;
  gap: 10px;
  padding-top: 10px;
  margin-top: 2px;
  border-top: 1px solid var(--line);
}

.log-path-value {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--text-dim);
  font-size: 11.5px;
}

.about-card {
  display: flex;
  align-items: center;
  gap: 14px;
}

.about-mark {
  width: 42px;
  height: 42px;
  border-radius: 13px;
  background: linear-gradient(135deg, #4b86f5, #2459d6);
  display: grid;
  place-items: center;
  box-shadow: 0 4px 12px rgba(47, 111, 237, 0.28);
}

.about-mark span {
  width: 16px;
  height: 16px;
  border-radius: 5px;
  background: #fff;
}

.about-text {
  flex: 1;
}

.about-text b {
  font-size: 13.5px;
}

.about-text .version {
  color: var(--text-faint);
  font-weight: 500;
  font-size: 11.5px;
  margin-left: 4px;
}

.about-text p {
  margin: 4px 0 0;
  font-size: 12px;
  color: var(--text-faint);
}

.about-info {
  color: var(--text-faint);
}
</style>
