import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { DuplexMode } from "../../lib/config";

export interface PrinterInfo {
  name: string;
  portName: string;
  status: string;
  statusCode: number;
  isDefault: boolean;
  supportsDuplex: boolean;
}

export interface PdfItem {
  name: string;
  path: string;
  size: number;
  pages: number | null;
  mtime: number;
  kind: "pdf" | "ofd" | "xml" | "image";
  printable: boolean;
  amount: number | null;
}

export interface ScanDetail {
  dir: string;
  path: string;
  amount: number | null;
  pages: number | null;
}

export interface PrintFailure {
  path: string;
  name: string;
  reason: string;
}

export interface PrintReport {
  ok: string[];
  failed: PrintFailure[];
}

export interface PrintProgress {
  index: number;
  total: number;
  name: string;
  ok: boolean | null;
}

export interface PrintEngineStatus {
  available: boolean;
  path: string | null;
}

export interface PrintHistoryFile {
  path: string;
  name: string;
  ok: boolean;
  reason?: string | null;
}

export interface PrintHistoryEntry {
  time: string;
  startedAt?: string;
  finishedAtMs?: number;
  durationMs?: number;
  printer: string;
  copies: number;
  duplex: DuplexMode;
  total: number;
  ok: number;
  failed: number;
  files?: PrintHistoryFile[];
}

export interface QueueJob {
  jobId: number;
  document: string;
  status: string;
  statusCode: number;
  pages: number;
  pagesPrinted: number;
  position: number;
}

export type FileStatusType = "info" | "primary" | "danger" | "warning" | "success";

export interface FileStatusInfo {
  key: "none" | "submitted" | "failed" | "printing" | "updated" | "queued" | "preview";
  text: string;
  type: FileStatusType;
}

export const printListPrinters = () => invoke<PrinterInfo[]>("print_list_printers");

export const printScanPdfs = (dir: string) => invoke<PdfItem[]>("print_scan_pdfs", { dir });

export const printScanDetails = (dir: string) => invoke<void>("print_scan_details", { dir });

export const printFiles = (paths: string[], printer: string, copies: number, duplex: DuplexMode) =>
  invoke<PrintReport>("print_files", { paths, printer, copies, duplex });

export const printEngineStatus = () => invoke<PrintEngineStatus>("print_engine_status");

export const printGetHistory = (limit = 100) =>
  invoke<PrintHistoryEntry[]>("print_get_history", { limit });

export const printClearHistory = () => invoke<number>("print_clear_history");

export const printListQueue = (printer: string) =>
  invoke<QueueJob[]>("print_list_queue", { printer });

export const printClearQueue = (printer: string) =>
  invoke<number>("print_clear_queue", { printer });

export interface RenameItem {
  oldPath: string;
  oldName: string;
  newName: string;
  kind: string;
  detail: string;
  status: "ready" | "ocr" | "same" | "duplicate" | "manual";
  isImage: boolean;
  mtime: number;
}

export interface RenameApplyItem {
  oldPath: string;
  newName: string;
}

export interface RenameFailure {
  path: string;
  name: string;
  reason: string;
}

export interface RenameResult {
  ok: string[];
  failed: RenameFailure[];
}

export interface PreviewData {
  kind: "pdf" | "image" | "text";
  name: string;
  dataUrl: string | null;
  text: string | null;
}

export const renameScan = (dir: string) => invoke<RenameItem[]>("rename_scan", { dir });

export const renameApply = (items: RenameApplyItem[]) =>
  invoke<RenameResult>("rename_apply", { items });

export interface RenameSuggest {
  newName: string;
  kind: string;
  status: "ready" | "same" | "ocr" | "duplicate" | "manual";
  detail: string;
  group: string[];
}

export const renameSuggest = (path: string) => invoke<RenameSuggest>("rename_suggest", { path });

export const renameCheck = (dir: string, oldPaths: string[], names: string[]) =>
  invoke<string[]>("rename_check", { dir, oldPaths, names });

export const previewFile = (path: string) => invoke<PreviewData>("preview_file", { path });
export const deleteFiles = (paths: string[]) => invoke<number>("app_delete_files", { paths });

export function onPrintProgress(handler: (progress: PrintProgress) => void): Promise<UnlistenFn> {
  return listen<PrintProgress>("print-progress", (event) => handler(event.payload));
}

export function onScanDetail(handler: (detail: ScanDetail) => void): Promise<UnlistenFn> {
  return listen<ScanDetail>("print-scan-detail", (event) => handler(event.payload));
}

export function onScanDone(handler: (payload: { dir: string }) => void): Promise<UnlistenFn> {
  return listen<{ dir: string }>("print-scan-done", (event) => handler(event.payload));
}

export function isDirectory(path: string): Promise<boolean> {
  return invoke<boolean>("app_is_dir", { path });
}
