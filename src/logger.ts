import { invoke } from "@tauri-apps/api/core";
import { server, session } from "./server";

type Capture = { body: string; created_at: string; id?: number; references?: string[] };
const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const dialog = $<HTMLDialogElement>("quickDialog");
const text = $<HTMLTextAreaElement>("quickText");
const form = $<HTMLFormElement>("quickForm");
const save = $<HTMLButtonElement>("saveQuick");
const entries = $("entries");

let before: number | undefined;
export async function listCaptures(more = false) {
  const offset = more ? entries.childElementCount : 0;
  const rows = session
    ? await server<Capture[]>({kind:"history", before:more ? before : undefined})
    : await invoke<Capture[]>("list_captures", {offset});
  before = rows.at(-1)?.id;
  if (!more) entries.replaceChildren();
  for (const row of rows.slice(0,100)) {
    const item = document.createElement("div");
    item.className = "record";
    const time = document.createElement("time");
    time.dateTime = row.created_at;
    time.textContent = new Date(row.created_at).toLocaleString();
    const body = document.createElement("div");
    body.textContent = row.body;
    if (row.references?.length) {
      const references = document.createElement("small");
      references.textContent = row.references.join(" / ");
      body.append(references);
    }
    item.append(time, body);
    entries.append(item);
  }
  $("older").hidden = session ? rows.length < 20 : rows.length <= 100;
  $("noCaptures").hidden = !!entries.childElementCount;
}

let timer = 0;
export function notice(message: string) {
  window.clearTimeout(timer);
  $("notice").textContent = message;
  timer = window.setTimeout(() => { $("notice").textContent = "" }, 4200);
}

let localDraft = "";
export function changeLogger() {
  if (session) localDraft = text.value;
  text.value = session ? "" : localDraft;
  entries.replaceChildren();
  before = undefined;
  $("quickError").textContent = "";
  notice("");
}

export function setupCapture(refresh: () => void, available: () => boolean) {
  $("capture").onclick = () => {
    if (!available()) return;
    $("captureTarget").textContent = (session ? session.username + " @ " + session.address : "Local") + " · Logger";
    $("quickError").textContent = "";
    dialog.showModal();
    text.focus();
  };
  $("cancelQuick").onclick = $("closeQuick").onclick = () => {
    if (!save.disabled) dialog.close();
  };
  dialog.oncancel = e => { if (save.disabled) e.preventDefault() };
  text.onkeydown = e => {
    if (e.ctrlKey && e.key === "Enter") {
      e.preventDefault();
      form.requestSubmit();
    }
  };
  form.onsubmit = async e => {
    e.preventDefault();
    if (save.disabled) return;
    const body = text.value.trim();
    if (!body) {
      $("quickError").textContent = "Enter a note.";
      text.focus();
      return;
    }
    text.readOnly = save.disabled = true;
    try {
      if (session) await server({kind:"capture",body});
      else await invoke("quick_capture", { body });
      form.reset();
      dialog.close();
      notice(session ? "Saved to server Logger" : "Saved to Logger");
      if (document.body.dataset.screen === "logger") refresh();
    } catch (error) {
      $("quickError").textContent = String(error);
    } finally {
      text.readOnly = save.disabled = false;
    }
  };
}
