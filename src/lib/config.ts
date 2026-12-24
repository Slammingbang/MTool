import { invoke } from "@tauri-apps/api/core";

export type ThemeMode = "system" | "light" | "dark";
export type DuplexMode = "simplex" | "duplexlong" | "duplexshort";

export interface UiConfig {
  theme: ThemeMode;
  lastModule: string;
  closeToTray: boolean;
  sidebarCollapsed: boolean;
  updateRepo: string;
  updateRepoGitee: string;
  logRetentionDays: number;
}

export interface PrintModuleConfig {
  lastDir: string;
  excludedFiles: string[];
  printer: string;
  copies: number;
  duplex: DuplexMode;
}

export interface AppConfig {
  ui: UiConfig;
  modules: {
    print: PrintModuleConfig;
    [key: string]: unknown;
  };
}

export const defaultConfig: AppConfig = {
  ui: {
    theme: "system",
    lastModule: "print",
    closeToTray: true,
    sidebarCollapsed: false,
    updateRepo: "Slammingbang/MTool",
    updateRepoGitee: "xiaobaibo/MTool",
    logRetentionDays: 7,
  },
  modules: {
    print: {
      lastDir: "",
      excludedFiles: [],
      printer: "",
      copies: 1,
      duplex: "simplex",
    },
  },
};

export function mergeConfig(raw: Partial<AppConfig> | null | undefined): AppConfig {
  const base = structuredClone(defaultConfig);
  if (!raw) return base;
  const ui = raw.ui ?? {};
  base.ui = { ...base.ui, ...ui };
  if (!base.ui.updateRepo.trim()) base.ui.updateRepo = "Slammingbang/MTool";
  if (!base.ui.updateRepoGitee.trim()) base.ui.updateRepoGitee = "xiaobaibo/MTool";
  base.ui.logRetentionDays = clampDays(Number(base.ui.logRetentionDays));
  const print = (raw.modules?.print ?? {}) as Partial<PrintModuleConfig>;
  base.modules.print = { ...base.modules.print, ...print };
  if (!Array.isArray(base.modules.print.excludedFiles)) base.modules.print.excludedFiles = [];
  base.modules.print.copies = clampCopies(Number(base.modules.print.copies));
  if (!["simplex", "duplexlong", "duplexshort"].includes(base.modules.print.duplex)) {
    base.modules.print.duplex = "simplex";
  }
  return base;
}

export function clampCopies(value: number): number {
  if (!Number.isFinite(value)) return 1;
  return Math.min(99, Math.max(1, Math.round(value)));
}

export function clampDays(value: number): number {
  if (!Number.isFinite(value)) return 7;
  return Math.min(365, Math.max(1, Math.round(value)));
}

export async function loadConfig(): Promise<AppConfig> {
  try {
    const raw = await invoke<AppConfig>("app_get_config");
    return mergeConfig(raw);
  } catch (error) {
    console.error("读取配置失败，使用默认配置", error);
    return structuredClone(defaultConfig);
  }
}

export async function saveConfig(config: AppConfig): Promise<void> {
  await invoke("app_set_config", { config });
}
