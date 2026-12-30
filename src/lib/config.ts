import { invoke } from "@tauri-apps/api/core";

export type ThemeMode = "system" | "light" | "dark";
export type DuplexMode = "simplex" | "duplexlong" | "duplexshort";
export type ConvertImageFormat = "png" | "jpg";

export interface UiConfig {
  theme: ThemeMode;
  lastModule: string;
  closeToTray: boolean;
  sidebarCollapsed: boolean;
  logRetentionDays: number;
}

export interface PrintModuleConfig {
  lastDir: string;
  printer: string;
  copies: number;
  duplex: DuplexMode;
  amountOverrides: Record<string, number>;
}

export interface ConvertModuleConfig {
  lastDir: string;
  lastOperation: string;
  imageFormat: ConvertImageFormat;
  dpi: number;
  overwrite: boolean;
  /** 用户是否手动指定过输出目录；false 时默认用数据目录下的 convert 子文件夹。 */
  customDir: boolean;
}

export interface AppConfig {
  ui: UiConfig;
  modules: {
    print: PrintModuleConfig;
    convert: ConvertModuleConfig;
    [key: string]: unknown;
  };
}

export const defaultConfig: AppConfig = {
  ui: {
    theme: "system",
    lastModule: "print",
    closeToTray: true,
    sidebarCollapsed: false,
    logRetentionDays: 7,
  },
  modules: {
    print: {
      lastDir: "",
      printer: "",
      copies: 1,
      duplex: "simplex",
      amountOverrides: {},
    },
    convert: {
      lastDir: "",
      lastOperation: "office2pdf",
      imageFormat: "png",
      dpi: 300,
      overwrite: false,
      customDir: false,
    },
  },
};

export function mergeConfig(raw: Partial<AppConfig> | null | undefined): AppConfig {
  const base = structuredClone(defaultConfig);
  if (!raw) return base;
  const ui = raw.ui ?? {};
  base.ui = { ...base.ui, ...ui };
  base.ui.logRetentionDays = clampDays(Number(base.ui.logRetentionDays));
  const print = (raw.modules?.print ?? {}) as Partial<PrintModuleConfig>;
  base.modules.print = { ...base.modules.print, ...print };
  base.modules.print.copies = clampCopies(Number(base.modules.print.copies));
  if (!["simplex", "duplexlong", "duplexshort"].includes(base.modules.print.duplex)) {
    base.modules.print.duplex = "simplex";
  }
  if (
    !base.modules.print.amountOverrides ||
    typeof base.modules.print.amountOverrides !== "object" ||
    Array.isArray(base.modules.print.amountOverrides)
  ) {
    base.modules.print.amountOverrides = {};
  }
  const convert = (raw.modules?.convert ?? {}) as Partial<ConvertModuleConfig>;
  base.modules.convert = { ...base.modules.convert, ...convert };
  if (!["png", "jpg"].includes(base.modules.convert.imageFormat)) {
    base.modules.convert.imageFormat = "png";
  }
  const storedDpi = Number(convert.dpi);
  // 旧版本默认 150 DPI，统一迁移到新的默认 300 DPI。
  base.modules.convert.dpi = storedDpi === 150 ? 300 : clampDpi(storedDpi);
  if (typeof base.modules.convert.overwrite !== "boolean") {
    base.modules.convert.overwrite = false;
  }
  if (!base.modules.convert.lastOperation || typeof base.modules.convert.lastOperation !== "string") {
    base.modules.convert.lastOperation = "office2pdf";
  }
  if (typeof base.modules.convert.lastDir !== "string") {
    base.modules.convert.lastDir = "";
  }
  if (typeof base.modules.convert.customDir !== "boolean") {
    base.modules.convert.customDir = false;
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

export function clampDpi(value: number): number {
  if (!Number.isFinite(value)) return 300;
  return Math.min(600, Math.max(72, Math.round(value)));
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
