# Using Ositium

## Workspaces and editing

Choose **Local** for SQLite or **Server** for an existing 1ntdb account. Click **Ositium** from a notebook, Logger or Settings to return to that workspace's library. Choose **Start** or **Sign out & start** there to switch workspaces. The top bar also has a light and dark theme switch.

- Use **+QS** anywhere to capture a short note. Choose **Save** or press Ctrl+Enter. **Logger** is always last in the local library and lists notes with the newest first. Quick captures are plain text and independent of the current notebook.
- Existing pages open in a full-window preview. Use **Pages** or Escape to toggle the page list, **Markdown** to edit, or **Split** in a wide window to see both views. Choose **New page** or press Ctrl+N to create a note.
- The page gear lets you rename the page. Local pages also support moving to **Deleted pages** after confirmation. Restore a local page in **Settings → Notebooks → Deleted pages**. If the original notebook is archived, restore the notebook first.

## Saving and backups

The app saves after 900 ms of inactivity, on Ctrl+S, before navigation and on normal window close. A failed save keeps the page open. Use **Save as copy** after a conflict. An abrupt shutdown can lose uncommitted changes. Keep regular backups of your workspace.

The local database is an unencrypted file named `workspace.db` in the platform's local application data directory under `app.ositium.desktop`. The default location depends on the platform.

| Platform | File |
| --- | --- |
| Windows | `%LOCALAPPDATA%\app.ositium.desktop\workspace.db` |
| Linux | `$XDG_DATA_HOME/app.ositium.desktop/workspace.db`, usually `~/.local/share/app.ositium.desktop/workspace.db` |

Close Ositium before copying this file. Keep backups outside the source tree. The development build and packaged app use the same local database for a given system account.

On first launch with schema 1 or 2, the app makes a checked SQLite backup named `workspace-v<version>-<id>.db` next to the original before upgrading it to schema 3. Older builds cannot open a schema 3 workspace. The backup reflects only the data present before the upgrade.

## Server preview

1. Start the existing 1ntdb web service. Choose **Server** in Ositium and enter its browser address, including the port. On the same computer, a local development server may use `http://127.0.0.1:8000`. On the network, use the actual HTTPS address, for example `https://server.example:8000`. The certificate must be trusted by the operating system. Omit the API path.
2. Choose **Test connection** to check service availability without credentials. Sign in with the account you use in the browser. The optional saved connection keeps only the address and timeout. Use **Forget** to remove a saved address.
3. Open an existing notebook or create one with **New notebook**. Open, create or edit Markdown pages. **Refresh** reloads the library and **Reload** fetches a fresh copy of the current page. Sheets are listed but disabled.
4. **+QS** saves to the account's journal. **Logger** reads the same history as the portal, including reference labels, in batches of 20. The connection button in the header shows the current account and destination. Use it to sign in again after expiry or to sign out.

Server changes are live. There is no automatic transfer or synchronization between SQLite and the server. Server sessions are held in memory. Server deletion, restoration and the news plugin are unavailable in this preview.

After a failed server page save, automatic writes pause. Use **Save** for an explicit retry or **Save as copy** to create a separate server page. **Save local .md** lets you keep the Markdown in a new file without a connection. **Reload** discards your edits after confirmation. If the response to a create or quick capture is lost, check the library or Logger before repeating it.

## News to Markdown

1. Choose **Local → Settings → Plugins**. Under **News to Markdown**, enter an unused notebook name and choose **Create and enable**. Names of archived notebooks are reserved too.
2. Select **Open notebook** and then **Archive article**. This tool appears only in the linked notebook. Paste a public HTTPS article URL and choose **Fetch article**.
3. Check the formatted preview against the original. Use **Edit Markdown** to make corrections. The final **Article information** section records the source, authors, publication and update times, section, keywords, language, retrieval time in UTC and source URLs when available.
4. Choose **Save .md file** to create a new UTF-8 file in a folder you select. Existing files are never replaced. **Add as page** creates a separate copy in the linked notebook. The file and notebook page are independent.

The binding follows the notebook ID across renames. Disabling the plugin preserves its notebook and articles. Re-enabling uses the same notebook. Archiving the notebook suspends access until you restore it under **Settings → Notebooks**.

The plugin requests the article and follows up to five redirects. It reads public HTML up to 5 MiB without using browser sessions or running page scripts. The Markdown contains inline photo references, source links and available captions and credits. Previewing the article requests public HTTPS photos. Saving waits for those requests to finish. The save message reports how many photos were included. A missing photo leaves its link intact.

- **Add as page** stores the original photo bytes in SQLite alongside the page in one transaction. Each image record keeps the source URL, save time, media type and available article URL, publisher, author and caption or credit. The app leaves embedded image metadata unchanged.
- The reader uses saved copies even when the plugin is disabled. Opening an older article with the plugin enabled attempts to save missing photos. Other notebooks do not request external images. Clicking a web link opens the system browser.
- **Save .md file** embeds the generated standalone image lines as data URLs. Some Markdown readers block data URLs. Keep the notebook copy for viewing in Ositium.
- Images are limited to JPEG, PNG, GIF, WebP and AVIF, up to 5 MiB each, 64 distinct image URLs and 48 MiB of photo data per article. The database and its backups grow as photos accumulate.

Some websites provide only a teaser or require sign-in, scripts or a subscription. Check the archive for missing text, unrelated content and private query parameters in URLs before sharing. A fetched draft can remain in memory until you replace it or quit.
