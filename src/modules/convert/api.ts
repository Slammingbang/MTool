import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface ConvertEngineStatus {
  word: boolean;
  excel: boolean;
  powerpoint: boolean;
  office: boolean;
  pdfium: boolean;
}

export interface ConvertOptions {
  imageFormat?: "png" | "jpg";
  dpi?: number;
  overwrite?: boolean;
}

export interface ConvertResult {
  input: string;
  ok: boolean;
  reason?: string | null;
  outputs: string[];
}

export interface ConvertReport {
  results: ConvertResult[];
  okCount: number;
  failCount: number;
}

export interface ConvertProgress {
  index: number;
  total: number;
  name: string;
  ok: boolean | null;
}

export interface ProbeItem {
  path: string;
  name: string;
  size: number;
  isFile: boolean;
}

export const convertEngineStatus = () => invoke<ConvertEngineStatus>("convert_engine_status");

export const convertProbe = (paths: string[]) => invoke<ProbeItem[]>("convert_probe", { paths });

export const convertRun = (
  operation: string,
  inputs: string[],
  outputDir: string,
  options: ConvertOptions,
) => invoke<ConvertReport>("convert_run", { operation, inputs, outputDir, options });

export function onConvertProgress(
  handler: (progress: ConvertProgress) => void,
): Promise<UnlistenFn> {
  return listen<ConvertProgress>("convert-progress", (event) => handler(event.payload));
}
