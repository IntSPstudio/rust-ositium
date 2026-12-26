import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { renderMarkdown } from "./preview";
import { setupNews } from "./news";
import { changeLogger, listCaptures, setupCapture, notice } from "./logger";
import { disconnect, server, session, setupServer } from "./server";

type Item = { id: string; name: string; unsupported?: boolean; pinned?: boolean };
export type Book = Item & { pages: number | null; archived: boolean; news_enabled: boolean | null };
type Page = { id: string; title: string; content: string; revision: number | string };
const $ = <T extends HTMLElement = HTMLElement>(s: string) => document.querySelector<T>(s)!;
const source = $<HTMLTextAreaElement>("#source");
const preview = $("#preview");
const dialog = $<HTMLDialogElement>("#nameDialog");
const input = $<HTMLInputElement>("#nameDialog input");
const status = $("#status");
let pages: Item[] = [], book: Book, page: Page | null = null;
let busy = false, timer = 0, pending: Promise<void> | null = null;
const dirty = () => !!page && source.value !== page.content.replace(/\r\n?/g,"\n");
const recent = new Map<string,string>();
let paused = false;
function writePage(current: Page, title: string, content: string): Promise<Page["revision"]> {
  if (!session) return invoke<number>("save_page", { ...current, title, content });
  if (typeof current.revision !== "string") throw new Error("Missing server revision.");
  return server<Page>({kind:"write",book:Number(book.id),title,content,
    existing:{id:Number(current.id),revision:current.revision}}).then(saved => saved.revision);
}

function message(error?: unknown) {
  $("#error").hidden = !error;
  $("#error").textContent = error ? String(error) : "";
  $("#copy").hidden = !(error || paused) || !dirty();
  $("#exportDraft").hidden = !paused || !dirty();
}
function changed() {
  clearTimeout(timer);
  status.textContent = dirty() ? "Unsaved" : "Saved";
  if (paused && !dirty()) { paused = false; message() }
  if (dirty() && !paused) timer = window.setTimeout(() => flush().catch(message), 900);
}
async function flush() {
  clearTimeout(timer);
  if (pending) await pending;
  if (!page || !dirty()) return;
  if (paused) throw new Error("Server edits are unsaved. Retry with Save, save a copy or export a local .md file before leaving.");
  const current = page;
  const content = source.value;
  status.textContent = "Saving…";
  pending = writePage(current,current.title,content).then(revision => {
    Object.assign(current, { content, revision });
    message();
    changed();
  }).catch(error => {
    paused = !!session;
    status.textContent = "Not saved";
    throw error;
  }).finally(() => { pending = null });
  await pending;
}

// Freeze input during navigation, but allow typing during background saves.
async function run(action: () => Promise<void>, saveFirst = true) {
  if (busy) return;
  busy = true;
  source.readOnly = true;
  try {
    if (saveFirst) await flush();
    message();
    await action();
  } catch (e) { message(e) }
  finally { busy = false; source.readOnly = false }
}
function button(parent: HTMLElement, label: string, click: () => void, current = false) {
  const b = document.createElement("button");
  b.textContent = label;
  b.onclick = click;
  if (current) b.setAttribute("aria-current", "page");
  parent.append(b);
  return b;
}
function theme(dark: boolean) {
  document.documentElement.dataset.theme = dark ? "dark" : "light";
  const toggle = $("#theme");
  toggle.title = dark ? "Switch to light theme" : "Switch to dark theme";
  toggle.setAttribute("aria-label", toggle.title);
}
theme(window.localStorage.getItem("ositium.theme") === "dark");
$("#theme").onclick = () => {
  theme(document.documentElement.dataset.theme !== "dark");
  window.localStorage.setItem("ositium.theme", document.documentElement.dataset.theme!);
};
type Screen = "start" | "library" | "preferences" | "editor" | "logger";
function showScreen(screen: Screen) {
  document.body.dataset.screen = screen;
  document.body.classList.remove("list", "reading");
  $("footer").hidden = screen === "start";
  $("#home").title = screen === "start" || screen === "library" ? "Start" : "Back to notebooks";
  for (const id of ["start", "library", "preferences", "logger"]) $("#" + id).hidden = screen !== id;
  $("main").hidden = screen !== "editor";
  if (screen === "start") $("#local").focus();
  if (screen !== "editor" && screen !== "start") $("#" + screen + " h1").focus();
}

function describe(parent: HTMLElement, item: Book) {
  const cover = document.createElement("span");
  cover.className = "cover";
  cover.dataset.color = String(item.id.charCodeAt(0) % 4);
  const detail = document.createElement("span");
  detail.className = "detail";
  const label = document.createElement("strong");
  label.textContent = item.name;
  const count = document.createElement("small");
  count.textContent = item.pages === null ? "Server notebook" : item.pages === 1 ? "1 page" : item.pages + " pages";
  detail.append(label, count);
  parent.append(cover, detail);
}

async function library(manage = false, initial?: Book[]) {
  if (manage && session) throw new Error("Notebook management is local only.");
  const books = initial ?? (session ? await server<Book[]>({kind:"books"}) : await invoke<Book[]>("list_books"));
  news.showLibrary(books);
  const active = books.filter(b => !b.archived);
  const archived = books.filter(b => b.archived);
  $("#notebooks").replaceChildren();
  $("#noBooks").hidden = !!session || active.length !== 0;
  $("#emptyServer").hidden = !session || active.length !== 0;
  $("#activeBooks").replaceChildren();
  $("#archivedBooks").replaceChildren();
  $("#archive").hidden = archived.length === 0;
  for (const item of books) {
    if (!manage) {
      if (item.archived) continue;
      const card = button($("#notebooks"), "", () => run(() => load(item)));
      describe(card, item);
      const arrow = document.createElement("span");
      arrow.className = "arrow";
      arrow.setAttribute("aria-hidden", "true");
      arrow.textContent = "›";
      card.append(arrow);
      continue;
    }
    const row = document.createElement("div");
    row.className = "record";
    describe(row, item);
    if (!item.archived) {
      button(row, "Rename", () => ask("Rename notebook", item.name, 120, async title => {
        await invoke("rename_book", { id: item.id, title });
        await library(true);
      }));
    }
    button(row, item.archived ? "Restore" : "Archive", () => run(async () => {
      await invoke("archive_book", { id: item.id, archived: !item.archived });
      await library(true);
    }));
    $(item.archived ? "#archivedBooks" : "#activeBooks").append(row);
  }
  if (manage) await showTrash();
  else {
    const logger = button($("#notebooks"), "", () => run(async () => {
      await listCaptures();
      showScreen("logger");
      $("#logger").scrollTop = 0;
    }));
    logger.id = "loggerBook";
    logger.innerHTML = '<span class="cover"></span><span class="detail"><strong>Logger</strong><small>Quick captures</small></span><span class="arrow" aria-hidden="true">›</span>';
  }
  showScreen(manage ? "preferences" : "library");
}

$("#older").onclick = () => run(() => listCaptures(true));
setupCapture(() => run(async () => {
  await listCaptures();
  $("#logger").scrollTop = 0;
}), () => !busy);

function workspace() {
  recent.clear();
  page = null;
  pages = [];
  source.value = "";
  preview.replaceChildren();
  $("#name").textContent = input.value = "";
  $("#pages").replaceChildren();
  $("#notebooks").replaceChildren();
  paused = false;
  changeLogger();
  message();
  const label = session ? session.username + " @ " + session.address : "Local · SQLite";
  $("#connection").hidden = $("#refreshBooks").hidden = $("#serverBook").hidden = !session;
  $("#connection").textContent = session ? "Connection · " + label : "";
  $("#connection").title = label;
  $("#capture").title = session ? "Quick capture to server Logger" : "Quick capture to local Logger";
  $("#chooseWorkspace").textContent = session ? "Sign out & start" : "Start";
  $("footer span").textContent = label;
  for (const selector of ["#library .heading small","#logger .heading small"]) {
    $(selector).textContent = session ? "Server workspace" : "Local workspace";
  }
}
function leave() {
  const discard = !!session && paused && dirty();
  if (discard && !window.confirm("Sign out and discard unsaved server edits? Cancel to save a local .md file first.")) return;
  return run(async () => {
    if (session) {
      if ($<HTMLTextAreaElement>("#quickText").value.trim()
          && !window.confirm("Sign out and discard your unsaved quick capture?")) return;
      await disconnect();
      workspace();
    }
    showScreen("start");
  }, !discard);
}
const connection = setupServer({
  available: () => !busy,
  connected: books => {
    workspace();
    void run(() => library(false,books),false);
  },
  leave,
});
$("#refreshBooks").onclick = () => run(() => library());
$("#serverBook").onclick = () => ask("New server notebook","",120, async title => {
  await server({kind:"create_book",title});
  await library();
});

type DeletedPage = { id: string; revision: number; title: string; notebook: string; archived: boolean; deleted_at: string };
async function showTrash() {
  const deleted = await invoke<DeletedPage[]>("list_deleted");
  $("#trash").hidden = !deleted.length;
  $("#deletedPages").replaceChildren();
  for (const item of deleted) {
    const row = document.createElement("div");
    row.className = "record";
    const detail = document.createElement("div");
    detail.className = "detail";
    const title = document.createElement("strong");
    title.textContent = item.title;
    const metadata = document.createElement("small");
    metadata.textContent = item.notebook + " · " + new Date(item.deleted_at).toLocaleString()
      + (item.archived ? " · Restore this notebook first" : "");
    detail.append(title,metadata);
    row.append(detail);
    button(row,"Restore",() => run(async () => {
      await invoke("set_page_deleted",{id:item.id,revision:item.revision,deleted:false});
      await library(true);
      notice("Page restored");
    })).disabled = item.archived;
    $("#deletedPages").append(row);
  }
}

// Remember the user's wide-screen preference when the window temporarily narrows.
type View = "markdown" | "split" | "normal";
const wide = window.matchMedia("(min-width: 1040px)");
let preferred: View = "normal";
let previewTimer = 0;
function followSource() {
  if (!$("article").classList.contains("split")) return;
  const range = source.scrollHeight - source.clientHeight;
  preview.scrollTop = range > 0 ? (source.scrollTop / range) * (preview.scrollHeight - preview.clientHeight) : 0;
}
function updatePreview() {
  window.clearTimeout(previewTimer);
  if (document.body.dataset.screen === "editor" && !preview.hidden && page) {
    void renderMarkdown(preview, source.value, book.news_enabled != null ? {book:book.id,page:page.id} : undefined);
    followSource();
  }
}
function layout() {
  const view = preferred === "split" && !wide.matches ? "markdown" : preferred;
  if (book) $("#name").textContent = view === "normal" && page ? book.name + " / " + page.title : book.name;
  document.body.classList.toggle("reading", view === "normal" && !!page && document.body.dataset.screen === "editor");
  $("#readerNews").hidden = view !== "normal" || !page || !book?.news_enabled;
  $("#split").hidden = !wide.matches;
  $("article").classList.toggle("split", view === "split");
  source.hidden = view === "normal";
  $("#tools").hidden = source.hidden || !page;
  preview.hidden = view === "markdown";
  for (const option of ["markdown","split","normal"]) {
    $("#" + option).setAttribute("aria-pressed", String(option === view));
  }
  updatePreview();
}
wide.addEventListener("change", layout);
source.onscroll = followSource;
for (const view of ["markdown","split","normal"] as const) {
  $("#" + view).onclick = () => {
    document.body.classList.remove("list");
    preferred = view;
    layout();
    if (!source.hidden) source.focus();
  };
}
function render() {
  $("#pages").replaceChildren();
  for (const p of pages) {
    const label = (p.pinned ? "★ " : "") + p.name + (p.unsupported ? " · Unsupported" : "");
    button($("#pages"),label,() => run(() => load(book,p.id)),page?.id === p.id).disabled = !!p.unsupported;
  }
  document.body.classList.remove("list");
  $("article").hidden = !page;
  $("#empty").hidden = !!page;
  $("#empty h2").textContent = pages.length ? "No supported Markdown pages" : "No pages yet";
  $("#reloadPage").hidden = !session || !page;
  for (const key of ["#save", "#settings", ".modes"]) $(key).hidden = !page;
  source.value = page?.content ?? "";
  message();
  source.scrollTop = 0;
  preview.scrollTop = 0;
  status.textContent = page ? "Saved" : "";
  layout();
  if (!page) $("#first").focus();
  else if (!source.hidden) source.focus();
  else preview.focus({ preventScroll: true });
}
async function load(selected: Book, pageId?: string, view: View = "normal") {
  const items = session ? await server<Item[]>({kind:"pages",book:Number(selected.id)}) :
    await invoke<Item[]>("list_pages", { book: selected.id });
  const supported = items.filter(p => !p.unsupported);
  const id = supported.find(p => p.id === (pageId ?? recent.get(selected.id)))?.id ?? supported[0]?.id;
  const next = !id ? null : session
    ? await server<Page>({kind:"open",book:Number(selected.id),id:Number(id)})
    : await invoke<Page>("open_page", { id });
  paused = false;
  book = selected; pages = items; page = next;
  preferred = view;
  news.showBook(selected);
  if (id) recent.set(book.id, id);
  showScreen("editor");
  render();
}
function ask(label: string, value: string, limit: number, apply: (title: string) => Promise<void>, saveFirst = true, canDelete = false) {
  if (busy) return;
  $("#nameDialog strong").textContent = label;
  $("#deletePage").hidden = !canDelete;
  $("#deleteHint").hidden = true;
  $("#applyName").hidden = input.hidden = false;
  $("#deletePage").textContent = "Delete page";
  input.maxLength = limit;
  input.value = value;
  $("#nameDialog form").onsubmit = e => {
    e.preventDefault();
    if (input.hidden) return;
    const title = input.value.trim();
    if (!title) return;
    dialog.close();
    run(() => apply(title), saveFirst);
  };
  dialog.showModal();
  input.select();
}
$("#deletePage").onclick = () => {
  if (!page || busy) return;
  if (!input.hidden) {
    $("#nameDialog strong").textContent = "Delete “" + page.title + "”?";
    $("#applyName").hidden = input.hidden = true;
    $("#deleteHint").hidden = false;
    $("#deletePage").textContent = "Confirm deletion";
    $("#cancelName").focus();
    return;
  }
  dialog.close();
  run(async () => {
    const {id,revision} = page!;
    await invoke("set_page_deleted", {id, revision, deleted: true});
    page = null;
    pages = pages.filter(item => item.id !== id);
    recent.delete(book.id);
    render();
    await load(book);
    notice("Page moved to Deleted pages");
  });
};
async function createPage(title: string, content: string, view: View) {
  if (session) {
    const saved = await server<Page>({kind:"write",book:Number(book.id),title,content});
    page = saved;
    paused = false;
    recent.set(book.id,saved.id);
    pages.push({id:saved.id,name:saved.title});
    preferred = view;
    render();
  } else {
    const id = await invoke<string>("create", {book:book.id,title,content});
    await load(book,id,view);
  }
}
function newPage() {
  ask("New page", "", 255, async title => {
    await createPage(title,"","markdown");
  });
}
$("#copy").onclick = () => ask("Save as copy", page?.title ?? "", 255, async title => {
  await createPage(title,source.value,"normal");
}, false);
$("#manage").onclick = $("#openSettings").onclick = () => session ? connection.open() : run(async () => {
  $("#manageBooks").click();
  await library(true);
});
$("#newBook").onclick = () => ask("New notebook", "", 120, async title => {
  await invoke("create", { book: null, title });
  await library(true);
});
$("#settings").onclick = () => ask("Page name", page!.title, 255, async title => {
  const p = page!;
  p.revision = await writePage(p,title,p.content);
  p.title = title;
  pages.find(i => i.id === p.id)!.name = title;
  render();
}, true, !session);
$("#local").onclick = () => run(() => library());
$("#chooseWorkspace").onclick = leave;
$("#home").onclick = () => ["start","library"].includes(document.body.dataset.screen!) ? leave() : run(() => library());
$("#back").onclick = () => run(async () => { document.body.classList.toggle("list") });
$("#readerNews").onclick = () => $("#clipNews").click();
$("#create").onclick = $("#first").onclick = newPage;
$("#cancelName").onclick = () => dialog.close();
$("#save").onclick = () => {
  if (busy) return;
  paused = false;
  void run(async () => {});
};
$("#reloadPage").onclick = () => {
  if (!session || !page || busy || pending) return;
  if (dirty() && !window.confirm("Discard your unsaved edits and reload the page from the server?")) return;
  clearTimeout(timer);
  void run(() => load(book,page!.id), false);
};
$("#exportDraft").onclick = () => run(async () => {
  if (await invoke<boolean>("export_draft",{markdown:source.value})) {
    notice("Local draft saved");
  }
},false);
source.oninput = () => {
  changed();
  window.clearTimeout(previewTimer);
  if (!preview.hidden) previewTimer = window.setTimeout(updatePreview, 100);
};
for (const [label, title, prefix, suffix] of [
  ["H1","Heading","# ",""],["H2","Subheading","## ",""],["𝐁","Bold","**","**"],
  ["𝐼","Italic","*","*"],["S̶","Strike","~~","~~"],["• ☰","List","- ",""],
  ["☑","Task","- [ ] ",""],["❞","Quote","> ",""],["</>","Code","~~~\n","\n~~~"]
]) {
  const b = button($("#tools"), label, () => {
    if (busy) return;
    const a = source.selectionStart, z = source.selectionEnd;
    const start = suffix ? a : source.value.lastIndexOf("\n", a - 1) + 1;
    source.focus();
    source.setRangeText(prefix + source.value.slice(start,z) + suffix, start,z);
    source.setSelectionRange(a + prefix.length,z + prefix.length);
    changed();
    updatePreview();
  });
  b.title = title;
  b.setAttribute("aria-label", title);
}
const news = setupNews({
  configure: save => run(async () => {
    await save();
    await library(true);
  }),
  open: (selected, pageId) => run(() => load(selected, pageId)),
});
document.addEventListener("keydown", e => {
  if (e.key === "F5" || (e.ctrlKey && e.key.toLowerCase() === "r")) e.preventDefault();
  if (document.querySelector("dialog[open]")) return;
  if (e.key === "Escape" && document.body.classList.contains("reading")) {
    document.body.classList.toggle("list");
  }
  if (!e.ctrlKey || document.body.dataset.screen !== "editor") return;
  if (e.key === "s") { e.preventDefault(); $("#save").click() }
  if (e.key === "n") { e.preventDefault(); newPage() }
});
const win = getCurrentWindow();
win.onCloseRequested(e => {
  e.preventDefault();
  if (connection.busy() || $<HTMLButtonElement>("#saveQuick").disabled) return;
  if (paused && dirty()) {
    if (window.confirm("Close and discard unsaved edits? Cancel to save a local .md file first.")) {
      void run(() => win.destroy(),false);
    }
    return;
  }
  run(() => win.destroy());
}).catch(message);
