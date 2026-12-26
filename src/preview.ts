import { invoke } from "@tauri-apps/api/core";
import MarkdownIt from "markdown-it";

const md = new MarkdownIt({ html: false, breaks: true });
md.validateLink = value => {
  try {
    const url = new URL(value);
    return /^https?:$/.test(url.protocol) && !url.username && !url.password;
  } catch {
    return false;
  }
};

// Keep network URLs out of img.src. Only the active news notebook may
// request image bytes through the desktop's restricted HTTPS client.
md.renderer.rules.image = (tokens, index) => {
  const token = tokens[index];
  const url = md.utils.escapeHtml(token.attrGet("src") ?? "");
  const alt = md.utils.escapeHtml(token.content || "Image");
  return `<span class="photo" data-image="${url}">${alt}</span>`;
};

const photos = new Map<string, Promise<string>>();
const maxCached = 16;
const cacheLimit = 24 * 1024 * 1024;
let cachedBytes = 0;
const sizes = new Map<string, number>();

type Context = {book: string; page: string} | {book: string; draft: string};
function fetchPhoto(context: Context, url: string) {
  const key = JSON.stringify([context,url]);
  const existing = photos.get(key);
  if (existing) return existing;
  const request = invoke<string>("article_image", { ...context, url }).then(data => {
    if (photos.get(key) === request) {
      sizes.set(key, data.length);
      cachedBytes += data.length;
      while (photos.size > maxCached || cachedBytes > cacheLimit) {
        const oldest = photos.keys().next().value!;
        cachedBytes -= sizes.get(oldest) ?? 0;
        photos.delete(oldest);
        sizes.delete(oldest);
      }
    }
    return data;
  }).catch(error => {
    if (photos.get(key) === request) photos.delete(key);
    throw error;
  });
  photos.set(key, request);
  return request;
}

async function loadPhotos(queue: HTMLElement[], context: Context) {
  while (queue.length) {
    const slot = queue.shift()!;
    if (!slot.isConnected) return;
    const url = slot.dataset.image!;
    const image = document.createElement("img");
    image.alt = slot.textContent || "Image";
    image.decoding = "async";
    const unavailable = () => { slot.textContent = image.alt + " · Image unavailable" };
    image.onerror = unavailable;
    try {
      const data = await fetchPhoto(context, url);
      if (!slot.isConnected) return;
      image.src = data;
      slot.replaceChildren(image);
    } catch {
      unavailable();
    }
  }
}

export async function renderMarkdown(container: HTMLElement, text: string, context?: Context): Promise<string[]> {
  container.innerHTML = md.render(text);
  container.onclick = event => {
    const link = (event.target as Element).closest("a");
    if (!link) return;
    event.preventDefault();
    invoke("open_web_link", { url: link.href }).catch(() => {
      link.title = "Could not open link. Copy its address instead.";
      link.textContent = link.href;
    });
  };
  container.onauxclick = e => e.preventDefault();
  if (!context) return [];
  const urls = new Set<string>();
  const queue: HTMLElement[] = [];
  for (const slot of Array.from(container.querySelectorAll<HTMLElement>(".photo"))) {
    const url = slot.dataset.image!;
    urls.add(url);
    if (!url.startsWith("https://") || urls.size > 64) {
      slot.textContent += " · Image unavailable";
    } else queue.push(slot);
  }
  await Promise.all(Array.from({length:3}, () => loadPhotos(queue, context)));
  return [...urls];
}
