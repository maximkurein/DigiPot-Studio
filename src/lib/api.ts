// One RPC for both runtimes:
//  • desktop (Tauri): invoke("rpc") → Rust Engine in-process
//  • web / remote lab: POST /api/rpc → digipot-server (same Engine over HTTP)

import { invoke } from "@tauri-apps/api/core";

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
export const isMac = typeof navigator !== "undefined" && /Mac/i.test(navigator.userAgent);

export async function rpc<T = unknown>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  if (isTauri) {
    return invoke<T>("rpc", { cmd, args });
  }
  const r = await fetch("/api/rpc", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ cmd, args }),
  });
  if (!r.ok) throw new Error(`HTTP ${r.status} — запущен ли digipot-server?`);
  const j = await r.json();
  if (!j.ok) throw new Error(j.error);
  return j.data as T;
}

/** Ask the local model (Ollama on this computer). Never sent anywhere else. */
export async function aiAsk(url: string, model: string, prompt: string): Promise<string> {
  if (isTauri) return invoke<string>("ai_ask", { url, model, prompt });
  const r = await fetch("/api/ai", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ url, model, prompt }) });
  if (!r.ok) throw new Error(`HTTP ${r.status}`);
  const j = await r.json();
  if (!j.ok) throw new Error(j.error);
  return j.data as string;
}

/** Open an external link: system browser in Tauri, new tab in the browser. */
export async function openUrl(url: string): Promise<void> {
  if (isTauri) {
    await invoke("open_url", { url });
    return;
  }
  window.open(url, "_blank", "noopener,noreferrer");
}

/** Copy text to the clipboard; `false` when the runtime forbids it. */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

/** Save a text file: native dialog in Tauri, download in the browser. */
export interface FileFilter {
  name: string;
  extensions: string[];
}

export async function saveTextFile(defaultName: string, text: string, filter: FileFilter = { name: "Конфигурация MCP4161", extensions: ["txt"] }): Promise<string | null> {
  if (isTauri) {
    const { save } = await import("@tauri-apps/plugin-dialog");
    const path = await save({ defaultPath: defaultName, filters: [filter] });
    if (!path) return null;
    await invoke("save_text", { path, text });
    return path;
  }
  const blob = new Blob([text], { type: "text/plain" });
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = defaultName;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 2000);
  return defaultName;
}

export async function openTextFile(filter: FileFilter = { name: "Конфигурация", extensions: ["txt", "csv", "h", "json"] }): Promise<string | null> {
  if (isTauri) {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const path = await open({ multiple: false, filters: [filter] });
    if (!path || Array.isArray(path)) return null;
    return invoke<string>("load_text", { path });
  }
  return new Promise((resolve) => {
    const inp = document.createElement("input");
    inp.type = "file";
    inp.accept = filter.extensions.map((x) => "." + x).join(",");
    inp.onchange = async () => {
      const f = inp.files?.[0];
      resolve(f ? await f.text() : null);
    };
    inp.click();
  });
}

/** «Правка кода»: bridge files, make and OpenOCD — desktop app only. */
export async function codeCall<T = unknown>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  if (!isTauri) throw new Error("Файлы и сборка доступны только в настольном приложении");
  return invoke<T>("code", { cmd, args });
}
