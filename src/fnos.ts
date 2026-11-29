import type { AppError } from "./types";

export const isFnos = import.meta.env.MODE === "fnos";
export const spreadsheetExtensions = ["xlsx", "xls", "csv"];
export type FileSelection = {
  directory?: boolean;
  multiple?: boolean;
  extensions: string[];
  description?: string;
  recursive?: boolean;
};

type Download = { token: string; name: string };
type UploadProgress = { loaded: number; total: number } | null;
let uploadProgress: UploadProgress = null;
const observers = new Set<() => void>();
let workspaceId = "";

export const getUploadProgress = () => uploadProgress;
export function subscribeUpload(observer: () => void) {
  observers.add(observer);
  return () => { observers.delete(observer); };
}
function reportUpload(progress: UploadProgress) {
  uploadProgress = progress;
  observers.forEach(observer => observer());
}

export function workbenchStorageKey(key: string) {
  return isFnos ? `fnos:${workspaceId}:${key}` : key;
}

function failed(message: string, code = "REQUEST"): AppError {
  return { code, message, field: null };
}

function requestHeaders(): Record<string, string> {
  return workspaceId
    ? { "X-GridFlow-Action": "1", "X-GridFlow-Workspace": workspaceId }
    : { "X-GridFlow-Action": "1" };
}

function apiUrl(path: string) { return `${import.meta.env.BASE_URL}api/${path}`; }

function parseReply<T>(status: number, payload: unknown): T {
  if (status === 401) throw failed("请登录飞牛桌面后重新打开汇格。", "ACCESS");
  if (status === 413) throw failed("文件或请求超过上传限制，请分批添加。", "LIMIT");
  if (status >= 200 && status < 300 && payload !== null) return payload as T;
  if (payload && typeof payload === "object" && "message" in payload) {
    if ("code" in payload && payload.code === "WORKSPACE_CHANGED") window.location.reload();
    throw payload;
  }
  throw failed(`飞牛服务未完成请求（HTTP ${status}），请稍后重试。`);
}

function downloadFile(download: Download) {
  const anchor = document.createElement("a");
  anchor.href = apiUrl(`download/${encodeURIComponent(download.token)}/${encodeURIComponent(download.name)}`);
  anchor.download = download.name;
  document.body.append(anchor);
  anchor.click();
  anchor.remove();
}

export function downloadExport(path: string) {
  const match = path.match(/\/web-exports\/([0-9a-f]{32})\/([^/]+)$/);
  if (!match) throw failed("没有可下载的导出文件，请重新导出。", "PATH");
  downloadFile({ token: match[1], name: match[2] });
}

export async function callFnos<T>(command: string, args: Record<string, unknown>): Promise<T> {
  const response = await fetch(apiUrl(`command/${encodeURIComponent(command)}`), {
    method: "POST",
    headers: { ...requestHeaders(), "Content-Type": "application/json" },
    body: JSON.stringify(args),
  });
  const reply = parseReply<{ data: T; download?: Download }>(response.status, await response.json().catch(() => null));
  workspaceId = response.headers.get("x-gridflow-workspace") ?? workspaceId;
  if (reply.download) downloadFile(reply.download);
  return reply.data;
}

export async function pickBrowserFiles(options: FileSelection): Promise<string[]> {
  const files = await new Promise<File[]>(resolve => {
    const input = document.createElement("input");
    input.type = "file";
    input.multiple = options.multiple ?? true;
    input.webkitdirectory = options.directory ?? false;
    input.accept = options.extensions.map(ext => `.${ext}`).join(",");
    input.hidden = true;
    const finish = (files: File[]) => { input.remove(); resolve(files); };
    input.addEventListener("change", () => finish(Array.from(input.files ?? [])), { once: true });
    input.addEventListener("cancel", () => finish([]), { once: true });
    document.body.append(input);
    input.click();
  });
  return files.length ? uploadFiles(files, options) : [];
}

export async function uploadFiles(files: File[], options: FileSelection): Promise<string[]> {
  if (uploadProgress) throw failed("已有文件正在上传，请稍候。", "BUSY");
  const accepted = files.filter(file => options.extensions.includes(file.name.split(".").at(-1)?.toLowerCase() ?? "")
    && !file.name.startsWith("~$")
    && (!options.directory || options.recursive || file.webkitRelativePath.split("/").length === 2));
  if (!accepted.length) throw failed("所选位置没有支持的文件。", "FORMAT");
  const total = accepted.reduce((sum, file) => sum + file.size, 0);
  if (accepted.length > 10000 || total > 500 * 1024 * 1024) {
    throw failed("一次最多上传 500 MB 或 10000 个文件，请分批添加。", "LIMIT");
  }
  const form = new FormData();
  for (const file of accepted) {
    form.append("file", file, encodeURIComponent(options.directory ? file.webkitRelativePath : file.name));
  }
  reportUpload({ loaded: 0, total });
  try {
    return await new Promise<string[]>((resolve, reject) => {
      const request = new XMLHttpRequest();
      request.open("POST", apiUrl(`upload/${options.directory ? "folder" : "files"}`));
      for (const [header, value] of Object.entries(requestHeaders())) request.setRequestHeader(header, value);
      request.responseType = "json";
      request.upload.onprogress = event => reportUpload({ loaded: event.loaded, total: event.total || total });
      request.onload = () => {
        try { resolve(parseReply<string[]>(request.status, request.response)); }
        catch (error) { reject(error); }
      };
      request.onerror = () => reject(failed("上传中断，请检查与 NAS 的连接后重试。"));
      request.onabort = () => reject(failed("上传已停止。", "CANCELLED"));
      request.send(form);
    });
  } finally {
    reportUpload(null);
  }
}

export function listenForBrowserFiles(onDrop: (files: File[]) => void) {
  function allow(event: DragEvent) {
    if (event.dataTransfer?.types.includes("Files")) event.preventDefault();
  }
  function drop(event: DragEvent) {
    allow(event);
    const files = Array.from(event.dataTransfer?.files ?? []);
    if (files.length) onDrop(files);
  }
  window.addEventListener("dragover", allow);
  window.addEventListener("drop", drop);
  return () => {
    window.removeEventListener("dragover", allow);
    window.removeEventListener("drop", drop);
  };
}
