import React, { useSyncExternalStore } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { getUploadProgress, isFnos, subscribeUpload } from "./fnos";
import "./style.css";

function UploadStatus() {
  const progress = useSyncExternalStore(subscribeUpload, getUploadProgress);
  if (!progress) return null;
  return <div className="fnos-upload-status" role="status">
    <span>{progress.total > 0 && progress.loaded >= progress.total ? "正在保存上传文件…" : "正在上传到 NAS…"}</span>
    <progress aria-label="文件上传进度" value={progress.total ? progress.loaded : undefined} max={progress.total || 1} />
  </div>;
}

createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
    {isFnos && <UploadStatus />}
  </React.StrictMode>,
);
