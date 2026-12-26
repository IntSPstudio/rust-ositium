import { invoke } from "@tauri-apps/api/core";
import type { Book } from "./main";

type Profile = { address: string; timeout: number };
type Session = Profile & { key: string; username: string };
type Login = Omit<Session,"timeout"> & { books: Book[] };
type Operation =
  | { kind: "books" }
  | { kind: "create_book"; title: string }
  | { kind: "pages"; book: number }
  | { kind: "open"; book: number; id: number }
  | { kind: "write"; book: number; title: string; content: string; existing?: { id: number; revision: string } }
  | { kind: "capture"; body: string }
  | { kind: "history"; before?: number };

export let session: Session | null = null;
export async function server<T>(action: Operation): Promise<T> {
  const key = session?.key;
  if (!key) throw new Error("Sign in to the server first.");
  const result = await invoke<T>("server_action", {key,action});
  if (session?.key !== key) throw new Error("The server session changed.");
  return result;
}

const storage = "ositium.servers";
function profiles(): Profile[] {
  try {
    const data = JSON.parse(window.localStorage.getItem(storage) ?? "[]");
    return data.filter((p: Profile) => typeof p?.address === "string" && Number.isInteger(p.timeout));
  } catch { return [] }
}

export function setupServer(actions: {
  connected: (books: Book[]) => void;
  leave: () => void;
  available: () => boolean;
}) {
  const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
  const dialog = $<HTMLDialogElement>("serverDialog");
  const fields = $<HTMLFieldSetElement>("serverFields");
  const connect = $<HTMLButtonElement>("connect");
  const profile = $<HTMLSelectElement>("profile");
  const address = $<HTMLInputElement>("address");
  const timeout = $<HTMLInputElement>("timeout");
  const user = $<HTMLInputElement>("username");
  const password = $<HTMLInputElement>("password");
  const remember = $<HTMLInputElement>("remember");
  const status = $("serverStatus");
  const check = () => ({address:address.value.trim(), timeout:timeout.valueAsNumber});
  function report(message = "", problem = false) {
    status.textContent = message;
    status.classList.toggle("problem",problem);
  }
  function options() {
    const saved = profiles();
    profile.replaceChildren(new window.Option("New connection",""));
    for (const p of saved) profile.add(new window.Option(p.address,p.address));
    $("savedServers").hidden = !!session || !saved.length;
  }
  profile.onchange = () => {
    const saved = profiles().find(p => p.address === profile.value);
    address.value = saved?.address ?? "";
    timeout.value = String(saved?.timeout ?? 15);
    user.value = password.value = "";
    remember.checked = !!saved;
    $<HTMLButtonElement>("forget").disabled = !saved;
    report();
  };
  $("forget").onclick = () => {
    window.localStorage.setItem(storage,JSON.stringify(profiles().filter(p => p.address !== profile.value)));
    options();
    profile.dispatchEvent(new window.Event("change"));
  };
  address.oninput = () => {
    password.value = "";
    report();
  };
  function open() {
    if (!actions.available()) return;
    options();
    password.value = "";
    address.readOnly = user.readOnly = !!session;
    $("signOut").hidden = !session;
    $("rememberLabel").hidden = !!session;
    $("serverTitle").textContent = session ? "Connection settings" : "Connect to 1ntdb";
    connect.textContent = session ? "Sign in again" : "Sign in";
    if (session) {
      address.value = session.address;
      user.value = session.username;
      timeout.value = String(session.timeout);
    } else {
      profile.selectedIndex = profile.options.length > 1 ? 1 : 0;
      profile.dispatchEvent(new window.Event("change"));
    }
    report();
    dialog.showModal();
    (session ? password : address.value ? user : address).focus();
  }
  async function perform(message: string, operation: () => Promise<void>) {
    if (fields.disabled) return;
    fields.disabled = connect.disabled = $<HTMLButtonElement>("signOut").disabled = true;
    report(message);
    try {
      await operation();
    } catch (e) { report(String(e),true) }
    finally {
      fields.disabled = connect.disabled = $<HTMLButtonElement>("signOut").disabled = false;
    }
  }
  $("remote").onclick = $("connection").onclick = open;
  $("closeServer").onclick = () => { if (!fields.disabled) dialog.close() };
  dialog.oncancel = e => { if (fields.disabled) e.preventDefault() };
  dialog.onclose = () => { password.value = "" };
  $("checkServer").onclick = () => {
    if (!address.reportValidity() || !timeout.reportValidity()) return;
    void perform("Testing connection…",async () => report(await invoke<string>("server_check",check())));
  };
  $("serverForm").onsubmit = e => {
    e.preventDefault();
    void perform("Signing in…", async () => {
      const target = check();
      const previous = session?.key;
      const request = invoke<Login>("server_connect",{
        ...target,username:user.value.trim(),password:password.value,previous:previous ?? null
      });
      password.value = "";
      const result = await request;
      session = {key:result.key,username:result.username,address:result.address,timeout:target.timeout};
      if (!previous && remember.checked) {
        const saved = profiles().filter(p => p.address !== result.address);
        saved.unshift({address:result.address,timeout:target.timeout});
        try { window.localStorage.setItem(storage,JSON.stringify(saved)) } catch { /* Session remains usable. */ }
      }
      dialog.close();
      if (!previous) actions.connected(result.books);
    });
  };
  $("signOut").onclick = () => {
    if (!fields.disabled) {
      dialog.close();
      actions.leave();
    }
  };
  return {open, busy: () => fields.disabled};
}

export async function disconnect() {
  if (!session) return;
  await invoke("server_disconnect",{key:session.key});
  session = null;
}
