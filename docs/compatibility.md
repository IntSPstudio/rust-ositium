# 1nt database server compatibility

The optional 1ntdb connector lets Ositium and the web client use the same notebooks and journal. The desktop app calls the web service. Database credentials, server source code and schema setup stay on the server.

See the [connection guide](guide.md#server-preview) for setup and [the Rust connector](../src-tauri/src/server.rs) for the implementation.

## Connection and account

Enter the server origin with its port, without credentials, a path, query or fragment. The client accepts HTTPS. It also accepts HTTP on numeric loopback addresses for a local service. It does not follow redirects or automatically retry requests.

| Request | Behavior |
| --- | --- |
| `GET /api/health` | **Test connection** checks the service without sending credentials. |
| `POST /api/login` | Sign in with a username and password. |
| `GET /api/auth/me` | Verify the account before opening the library. |

Rust keeps the bearer token in memory. The interface receives a session identifier, the verified username, the server origin and a list of notebooks. Signing in again requires the same account and origin. Signing out clears the session. Remembering a connection saves only the address and timeout on the device.

## Notebooks and Markdown pages

The following paths are relative to `/api/docart/books`. Book and page IDs are positive integers scoped to a server and account.

| Method | Path | Purpose |
| --- | --- | --- |
| GET | Base path | List active notebooks. |
| POST | Base path | Create a notebook with a name. |
| GET | `/{book}` | Get ordered page summaries and pin state. |
| GET | `/{book}/pages/{page}` | Read a Markdown page and its revision. |
| POST | `/{book}/pages` | Create a page with title and content. |
| PUT | `/{book}/pages/{page}` | Update the title and content using the last server revision. |

Notebook names allow 1–120 characters, page titles 1–255 and content up to 1,000,000. The client treats a revision as an opaque string of 64 lowercase hexadecimal characters. It uses the returned revision for the next update. The preview does not edit sheets or unknown page types, accept missing revisions, or delete remote data.

## Quick capture and Logger

**+QS** sends `POST /api/journal` with a single `body` field of 1–10,000 trimmed characters. Logger uses `GET /api/journal` to retrieve up to 20 entries per request, newest first. For older entries the client sends the last ID as the `before` query parameter. Timestamps appear in local time alongside available context, target and detail references.

## Save failures

A failed page save pauses automatic writes and keeps the text in the editor.

- **Session expired** — open **Connection** and sign in again to the same account.
- **Conflict (409)** — use **Save as copy** to keep both versions, or **Reload** to discard the local edits after confirmation.
- **Access denied, missing page or lost connection** — use **Save local .md** to export the current draft. Check the server before retrying an operation if its outcome is uncertain.

## Test coverage

The [Rust tests](../src-tauri/src/server/tests.rs) use a disposable loopback HTTP service. The [interface tests](../tests/server.test.mjs) use a mock desktop bridge. They cover connection settings, session scope, read and write requests, conflicts and journal access. Live interoperability with a deployed service remains unverified.
