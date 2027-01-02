<script setup lang="ts">
import { computed, ref, shallowRef, watch } from "vue";
import { ElMessage } from "element-plus";
import { Download, Refresh, WarningFilled } from "@element-plus/icons-vue";
import { check, type Update } from "@tauri-apps/plugin-updater";

const props = defineProps<{
  modelValue: boolean;
  currentVersion: string;
}>();

const emit = defineEmits<{
  "update:modelValue": [value: boolean];
}>();

const checking = ref(false);
const installing = ref(false);
const info = shallowRef<Update | null>(null);
const error = ref("");
const downloaded = ref(0);
const total = ref<number | undefined>(undefined);

const percent = computed(() => {
  if (!total.value) return 0;
  return Math.min(100, Math.round((downloaded.value / total.value) * 100));
});

const downloadedText = computed(() => {
  const mb = (downloaded.value / 1024 / 1024).toFixed(1);
  return total.value ? `${mb} / ${(total.value / 1024 / 1024).toFixed(1)} MB` : `${mb} MB`;
});

function errorText(value: unknown): string {
  if (typeof value === "string") return value;
  if (value instanceof Error) return value.message;
  return String(value ?? "未知错误");
}

async function runCheck() {
  if (checking.value || installing.value) return;
  checking.value = true;
  error.value = "";
  info.value = null;
  downloaded.value = 0;
  total.value = undefined;
  try {
    info.value = await check({ timeout: 30000 });
  } catch (reason) {
    error.value = errorText(reason);
  } finally {
    checking.value = false;
  }
}

async function installUpdate() {
  const update = info.value;
  if (!update || installing.value) return;
  installing.value = true;
  downloaded.value = 0;
  total.value = undefined;
  try {
    await update.downloadAndInstall(
      (event) => {
        if (event.event === "Started") {
          total.value = event.data.contentLength;
        } else if (event.event === "Progress") {
          downloaded.value += event.data.chunkLength;
        } else if (event.event === "Finished") {
          downloaded.value = total.value ?? downloaded.value;
        }
      },
      { restartAfterInstall: true },
    );
  } catch (reason) {
    installing.value = false;
    ElMessage.error(`更新失败：${errorText(reason)}`);
  }
}

watch(
  () => props.modelValue,
  (open) => {
    if (open) void runCheck();
  },
  { immediate: true },
);
</script>

<template>
  <el-dialog
    :model-value="modelValue"
    title="检查更新"
    width="580px"
    align-center
    :close-on-click-modal="!installing"
    :close-on-press-escape="!installing"
    :show-close="!installing"
    @update:model-value="(value: boolean) => !installing && emit('update:modelValue', value)"
  >
    <div class="update-body">
      <div class="version-row">
        <span class="version-label">当前版本</span>
        <span class="version-value mono">v{{ currentVersion }}</span>
      </div>

      <div v-if="checking" class="checking">
        <el-icon class="spin" :size="18"><Refresh /></el-icon>
        <span>正在检查更新…</span>
      </div>

      <template v-else-if="info">
        <div class="version-row">
          <span class="version-label">最新版本</span>
          <span class="version-value mono">v{{ info.version }}</span>
        </div>
        <div class="result-banner available">
          <el-icon :size="18"><Download /></el-icon>
          <span>发现新版本，可以直接在软件内更新。</span>
        </div>
        <div v-if="info.body" class="release-notes">
          <div class="notes-title">更新内容</div>
          <div class="notes-body">{{ info.body }}</div>
        </div>

        <div v-if="installing" class="progress-box">
          <div class="progress-head">
            <span>正在下载更新</span>
            <span class="mono">{{ percent }}% · {{ downloadedText }}</span>
          </div>
          <el-progress :percentage="percent" :stroke-width="8" :show-text="false" />
          <p class="progress-hint">下载完成后会自动安装并重启，请不要关闭软件。</p>
        </div>
      </template>

      <div v-else-if="!error" class="result-banner">
        <el-icon :size="18"><WarningFilled /></el-icon>
        <span>当前已经是最新版本。</span>
      </div>

      <div v-else class="error-box">
        <el-icon :size="18"><WarningFilled /></el-icon>
        <div>
          <p>{{ error || "检查更新失败" }}</p>
          <p class="error-hint">请检查网络，或稍后重新检查。</p>
        </div>
      </div>
    </div>

    <template #footer>
      <el-button v-if="!installing" :loading="checking" :icon="Refresh" @click="runCheck">重新检查</el-button>
      <el-button
        v-if="info && !installing"
        type="primary"
        :icon="Download"
        @click="installUpdate"
      >
        立即更新
      </el-button>
      <el-button v-if="!installing" type="primary" plain @click="emit('update:modelValue', false)">关闭</el-button>
    </template>
  </el-dialog>
</template>

<style scoped>
.update-body {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.version-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.version-label {
  font-size: 12.5px;
  color: var(--text-dim);
}

.version-value {
  font-size: 13.5px;
  font-weight: 650;
}

.checking {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 18px 0;
  color: var(--text-dim);
  font-size: 13px;
}

.spin {
  animation: spin 1s linear infinite;
}

@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}

.result-banner {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 12px;
  border-radius: var(--radius-sm);
  background: var(--panel);
  border: 1px solid var(--line);
  color: var(--text-dim);
  font-size: 12.5px;
}

.result-banner.available {
  color: var(--accent);
  background: var(--accent-weak);
  border-color: color-mix(in srgb, var(--accent) 22%, var(--line));
}

.release-notes {
  border: 1px solid var(--line);
  border-radius: var(--radius-sm);
  overflow: hidden;
}

.notes-title {
  padding: 8px 12px;
  font-size: 12.5px;
  font-weight: 650;
  background: color-mix(in srgb, var(--bg) 55%, var(--panel));
  border-bottom: 1px solid var(--line);
}

.notes-body {
  padding: 10px 12px;
  max-height: 220px;
  overflow: auto;
  color: var(--text-dim);
  font-size: 12.5px;
  line-height: 1.75;
  white-space: pre-wrap;
}

.progress-box {
  padding: 12px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--line);
  background: color-mix(in srgb, var(--bg) 55%, var(--panel));
}

.progress-head {
  display: flex;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 8px;
  font-size: 12px;
  color: var(--text-dim);
}

.progress-hint {
  margin: 8px 0 0;
  font-size: 11.5px;
  color: var(--text-faint);
}

.error-box {
  display: flex;
  align-items: flex-start;
  gap: 9px;
  padding: 12px;
  border-radius: var(--radius-sm);
  background: var(--danger-weak);
  color: var(--danger);
  font-size: 12.5px;
}

.error-box p {
  margin: 0;
}

.error-hint {
  margin-top: 5px !important;
  color: var(--text-dim);
  font-size: 11.5px;
}
</style>
