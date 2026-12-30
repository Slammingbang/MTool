export type OperationId = "office2pdf" | "pdf2docx" | "pdf2img" | "img2pdf" | "pdf2txt";
export type OfficeKind = "word" | "excel" | "powerpoint";

export interface OperationDef {
  id: OperationId;
  name: string;
  desc: string;
  icon: string;
  /** 允许的输入扩展名，小写、不带点。 */
  accept: string[];
  /** 输出类型文字，用于界面展示。 */
  output: string;
  /** 需要哪个 Office 组件；"any" 表示任一即可，缺省表示纯本地处理。 */
  office?: OfficeKind | "any";
  /** 该转换可用的设置项。 */
  options?: Array<"imageFormat" | "dpi">;
  /** 是否将多个输入合并为一个输出文件。 */
  merge?: boolean;
}

export const OPERATIONS: OperationDef[] = [
  {
    id: "office2pdf",
    name: "文档转 PDF",
    desc: "Word / Excel / PPT / 文本一键转 PDF",
    icon: "Document",
    accept: [
      "doc",
      "docx",
      "docm",
      "rtf",
      "txt",
      "odt",
      "xls",
      "xlsx",
      "xlsm",
      "csv",
      "ods",
      "ppt",
      "pptx",
      "pptm",
      "odp",
    ],
    output: "PDF",
    office: "any",
  },
  {
    id: "pdf2docx",
    name: "PDF 转 Word",
    desc: "可编辑的 .docx，保留排版",
    icon: "Files",
    accept: ["pdf"],
    output: "Word (.docx)",
    office: "word",
  },
  {
    id: "pdf2img",
    name: "PDF 转图片",
    desc: "每页导出为 PNG / JPG",
    icon: "Picture",
    accept: ["pdf"],
    output: "图片",
    options: ["imageFormat", "dpi"],
  },
  {
    id: "img2pdf",
    name: "图片转 PDF",
    desc: "多张图片合并成一个 PDF",
    icon: "MagicStick",
    accept: ["png", "jpg", "jpeg", "bmp", "gif"],
    output: "PDF",
    merge: true,
  },
  {
    id: "pdf2txt",
    name: "PDF 转文本",
    desc: "提取 PDF 中的纯文字",
    icon: "Tickets",
    accept: ["pdf"],
    output: "文本 (.txt)",
  },
];

export function findOperation(id: string): OperationDef | undefined {
  return OPERATIONS.find((operation) => operation.id === id);
}

export function acceptExtensions(def: OperationDef): string[] {
  return def.accept.map((extension) => `.${extension}`);
}

export function isAccepted(def: OperationDef, path: string): boolean {
  const match = /\.([^.\\/]+)$/.exec(path);
  if (!match) return false;
  return def.accept.includes(match[1].toLowerCase());
}
