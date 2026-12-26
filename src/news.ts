import { invoke } from "@tauri-apps/api/core";
import type { Book } from "./main";
import { renderMarkdown } from "./preview";
import { notice } from "./logger";

type Article = { title: string; markdown: string; warning: string | null; draft: string };
type Actions = {
  configure: (save: () => Promise<unknown>) => void;
  open: (book: Book, pageId?: string) => void;
};

export function setupNews(actions: Actions) {
  const byId = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
  const dialog = byId<HTMLDialogElement>("newsDialog");
  const enabled = byId<HTMLInputElement>("newsEnabled");
  const url = byId<HTMLInputElement>("articleUrl");
  const content = byId<HTMLTextAreaElement>("articleText");
  const preview = byId("articlePreview");
  const name = byId<HTMLInputElement>("newsName");
  const clip = byId("clipNews");
  const status = byId("newsStatus");
  const result = byId("newsResult");
  const warning = byId("newsWarning");
  const fetchButton = byId<HTMLButtonElement>("fetchNews");
  const addButton = byId<HTMLButtonElement>("addArticle");
  const exportButton = byId<HTMLButtonElement>("exportArticle");
  const closeButton = byId<HTMLButtonElement>("closeNews");
  let binding: Book | undefined;
  let active: Book | undefined;
  let article: Article | null = null;
  let busy = false;

  function report(message = "", problem = false) {
    status.textContent = message;
    status.classList.toggle("problem", problem);
  }
  function showLibrary(books: Book[]) {
    active = undefined;
    clip.hidden = true;
    binding = books.find(b => b.news_enabled != null);
    byId("newsSetup").hidden = !!binding;
    byId("newsBinding").hidden = !binding;
    byId("newsSwitch").hidden = !binding || binding.archived;
    if (!binding) return;
    enabled.checked = !!binding.news_enabled;
    byId("newsBookName").textContent = binding.name;
    byId("openNewsBook").hidden = binding.archived;
    byId("bindingHint").textContent = binding.archived
      ? "This notebook is archived. Restore it under Notebooks to use the plugin."
      : enabled.checked
        ? "Choose Archive article to save text and photos. Opening older articles downloads missing photos when available."
        : "Disabled. Your notebook and its pages are preserved.";
  }
  function showBook(book: Book) {
    active = book.news_enabled && !book.archived ? book : undefined;
    clip.hidden = !active;
  }
  byId("newsSetup").onsubmit = e => {
    e.preventDefault();
    const title = name.value.trim();
    actions.configure(() => invoke("activate_news", { title }));
  };
  enabled.onchange = () => {
    if (!binding) return;
    const book = binding.id;
    const next = enabled.checked;
    enabled.checked = !!binding.news_enabled;
    actions.configure(() => invoke("toggle_news", { book, enabled: next }));
  };
  byId("openNewsBook").onclick = () => {
    if (binding && !binding.archived) actions.open(binding);
  };

  function settings(plugins: boolean) {
    byId("manageBooks").setAttribute("aria-pressed",String(!plugins));
    byId("managePlugins").setAttribute("aria-pressed",String(plugins));
    byId("bookSettings").hidden = plugins;
    byId("pluginSettings").hidden = !plugins;
  }
  byId("manageBooks").onclick = () => settings(false);
  byId("managePlugins").onclick = () => settings(true);

  async function perform(label: string, action: () => Promise<void>) {
    if (busy) return;
    busy = true;
    report(label);
    url.readOnly = content.readOnly = true;
    fetchButton.disabled = addButton.disabled = exportButton.disabled = closeButton.disabled = true;
    try {
      await action();
    } catch (e) {
      report(String(e),true);
    } finally {
      busy = false;
      url.readOnly = content.readOnly = false;
      fetchButton.disabled = addButton.disabled = exportButton.disabled = closeButton.disabled = false;
    }
  }

  clip.onclick = () => {
    if (!active || busy) return;
    byId("targetBook").textContent = active.name;
    dialog.showModal();
    url.focus();
  };
  dialog.oncancel = e => { if (busy) e.preventDefault() };
  closeButton.onclick = () => dialog.close();

  let rendered = "";
  let loading = Promise.resolve<string[]>([]);
  function renderArticle() {
    if (!active || !article) return;
    rendered = content.value;
    loading = renderMarkdown(preview, rendered, {book:active.id,draft:article.draft});
  }
  async function snapshot() {
    if (!article) throw new Error("Fetch an article first.");
    if (rendered !== content.value) renderArticle();
    return {draft:article.draft, urls:await loading};
  }
  function imageStatus(saved: number, total: number) {
    return total ? " · " + saved + "/" + total + " photos saved" : "";
  }
  function showArticle(edit: boolean) {
    preview.hidden = edit;
    content.hidden = !edit;
    byId("showArticle").setAttribute("aria-pressed", String(!edit));
    byId("editArticle").setAttribute("aria-pressed", String(edit));
    if (edit) content.focus();
    else {
      renderArticle();
      preview.scrollTop = 0;
    }
  }
  byId("showArticle").onclick = () => { if (!busy) showArticle(false) };
  byId("editArticle").onclick = () => { if (!busy) showArticle(true) };

  byId("newsForm").onsubmit = e => {
    e.preventDefault();
    perform("Fetching article…", async () => {
      if (article && content.value !== article.markdown &&
          !window.confirm("Replace your edited Markdown with another article?")) {
        report();
        return;
      }
      if (!active) return;
      const next = await invoke<Article>("fetch_article",{book:active.id,url:url.value.trim()});
      article = next;
      content.value = next.markdown;
      content.scrollTop = 0;
      warning.hidden = !next.warning;
      warning.textContent = next.warning ?? "";
      result.hidden = false;
      showArticle(false);
      report();
    });
  };
  url.oninput = () => {
    result.hidden = true;
    report();
  };
  content.oninput = () => report();

  function title() {
    return (content.value.match(/^#\s+([^\n]+)/m)?.[1].trim() || article?.title || "Article").slice(0,255);
  }
  exportButton.onclick = () => perform("Preparing photos…", async () => {
    if (!active) return;
    const images = await snapshot();
    report("Choose a destination…");
    const file = await invoke<[string, number] | null>("export_article",{ book:active.id, title:title(), markdown:content.value, ...images });
    if (!file) return report("Save cancelled.");
    report("Saved to " + file[0] + imageStatus(file[1],images.urls.length), file[1] < images.urls.length);
  });
  addButton.onclick = () => perform("Saving page and photos…", async () => {
    if (!content.value.trim()) throw new Error("The note is empty.");
    if (!active) return;
    const images = await snapshot();
    const [id,count] = await invoke<[string, number]>("add_article", {book:active.id,title:title(),content:content.value,...images});
    const summary = "Page saved" + imageStatus(count,images.urls.length);
    report(summary,count < images.urls.length);
    notice(summary);
    dialog.close();
    actions.open(active,id);
  });
  return { dialog, showLibrary, showBook };
}
