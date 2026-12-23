import { defineStore } from "pinia";
import {
  defaultConfig,
  loadConfig,
  saveConfig,
  type AppConfig,
  type ThemeMode,
} from "../lib/config";

let saveTimer: ReturnType<typeof setTimeout> | undefined;
let initPromise: Promise<void> | null = null;

export const useAppStore = defineStore("app", {
  state: () => ({
    config: structuredClone(defaultConfig) as AppConfig,
    ready: false,
    systemDark: false,
  }),
  getters: {
    themeMode(state): ThemeMode {
      return state.config.ui.theme;
    },
    isDark(state): boolean {
      const mode = state.config.ui.theme;
      if (mode === "dark") return true;
      if (mode === "light") return false;
      return state.systemDark;
    },
  },
  actions: {
    async init() {
      if (this.ready) return;
      if (!initPromise) {
        initPromise = (async () => {
          this.config = await loadConfig();
          const media = window.matchMedia("(prefers-color-scheme: dark)");
          this.systemDark = media.matches;
          media.addEventListener("change", (event) => {
            this.systemDark = event.matches;
            this.applyTheme();
          });
          this.applyTheme();
          this.ready = true;
        })();
      }
      await initPromise;
    },
    applyTheme() {
      document.documentElement.classList.toggle("dark", this.isDark);
      document.documentElement.dataset.theme = this.isDark ? "dark" : "light";
    },
    setTheme(theme: ThemeMode) {
      this.config.ui.theme = theme;
      this.applyTheme();
      this.persist();
    },
    setSidebarCollapsed(collapsed: boolean) {
      this.config.ui.sidebarCollapsed = collapsed;
      this.persist();
    },
    setCloseToTray(value: boolean) {
      this.config.ui.closeToTray = value;
      this.persist();
    },
    setLogRetentionDays(days: number) {
      this.config.ui.logRetentionDays = Math.min(365, Math.max(1, Math.round(days)));
      this.persist();
    },
    setLastModule(id: string) {
      if (this.config.ui.lastModule === id) return;
      this.config.ui.lastModule = id;
      this.persist();
    },
    persist() {
      if (saveTimer) clearTimeout(saveTimer);
      saveTimer = setTimeout(() => {
        saveConfig(this.config).catch((error) => console.error("保存配置失败", error));
      }, 300);
    },
  },
});
