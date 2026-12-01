# lodestash-mcp

Written 2026-11-16 (v2 plan P4). Lodestash's MCP server: a standalone binary that an MCP host
(Codex, Claude Code, …) starts over **stdio** — or, with `--http`, serves over Streamable HTTP on
loopback ([below](#streamable-http---http)). It is a thin client of the running Lodestash app
([ADR-0022](../../docs/decisions/ADR-0022-mcp-is-a-standalone-thin-client.md), v2 spec §7): it never
opens the catalog, and every tool is answered by the app's `/v1` API.

- **Tools** are the `Agent` operations of the protocol catalog (`lodestash-protocol`'s
  `OPERATIONS`): name, description and input schema come from the catalog. One generic path serves
  them all — input → the operation's HTTP request → the app → the answer. A new agent operation in
  the catalog is a new tool here with nothing to write.
- **The app's REST answer is the tool's answer.** The shapes are `docs/ENGINE-API.md` §2–§8:
  a JSON body becomes the structured content plus the same JSON as text (REST's containers —
  `{results}`, `{tags}`, `{packages}` … — and REST's default limits); an `image/*` body
  (`get_asset_preview`) becomes an image block; a non-2xx answer becomes `isError: true` carrying
  the app's error envelope `{error: {code, message, detail}}`.
- **`get_server_info`** adds `mcp: {version, transport, handshake, port}` to the app's answer, so a
  host can see which server and which `engine.json` it is talking through. Paths a model reads —
  here and in errors — show the home directory as `~`; the full path is in the log on stderr.
- **One resource:** `asset://{id}/file` (the `file_resource_uri` asset summaries carry) reads the
  app's `GET /v1/assets/{id}/file`, inline up to 4 MiB.
- **Errors.** Input the operation refuses → `isError`, code `invalid`, nothing sent. No app
  answering and none could be started → `isError`, code `app_unavailable`, with `detail` naming the
  handshake file and whether the request was sent (`sent`). The app this server started is still
  coming up → `isError`, code `app_starting`, `sent: false`: ask again. An unknown tool name → a
  JSON-RPC error. **Nothing is retried:** a request that reached the app and got no answer may have
  been applied.
- **Leaving.** The server exits within about a second of the host closing stdin, even with a call
  still waiting on the app.

## Finding and starting the app

On **every** call the server reads the app's handshake file (`engine.json`, ENGINE-API §1):
`LODESTASH_ENGINE_JSON` if set, else `%LOCALAPPDATA%\Lodestash\engine.json` (Windows),
`~/Library/Application Support/Lodestash/engine.json` (macOS), `~/.local/share/lodestash/engine.json`
(Linux).

**The file is trusted only while the process it names is running**
([ADR-0024](../../docs/decisions/ADR-0024-the-boundary-fails-closed.md)). Every request carries the
session token, and a crashed app leaves its file behind while its port goes to whoever binds it
next. So the handshake's `pid` is checked first — before the version, before a connection — and a
file whose process is gone is treated as no file. (Windows: `OpenProcess` + `GetExitCodeProcess`;
Linux and macOS: `kill(pid, 0)`. A pid this user cannot query is not the app. The OS reuses pids,
so a dead app's pid can come to name some other live process; that leaves a narrow window, which
the app closes on a clean exit by removing its file.) A *running* app whose `api_version` is not
`v1` is refused.

If the file is missing, stale, or its port refuses the connection, the server launches the app with
`--background` — detached, in the app's own directory, no stdio, outside the host's job where
Windows allows it — and the call waits up to **20 s** for a `v1` handshake, written by a live
process, whose port answers. The binary is, in order:

1. `LODESTASH_APP` — when set, the only candidate (if it names nothing, the answer is
   `app_unavailable`; it never falls through to another binary);
2. `lodestash-desktop` (`.exe` on Windows) beside this binary;
3. the `exe` the last handshake recorded — the least trusted, since it is a string in a file. It
   is used only when it is an absolute path on a local disk (no UNC or network-drive path on
   Windows; on Linux and macOS a network mount is not told apart) to a file named
   `lodestash-desktop` or `lodestash-desktop.exe`.

**One launch at a time.** The process the server started is remembered while it runs. If it takes
longer than one call's 20 s to come up, that call and the ones after it answer `app_starting` and
wait for the same process — none starts a second app. A start that exits with a failure before
publishing is reported at once as `app_unavailable`.

The launched app is given `LODESTASH_ENGINE_JSON` naming the file the server waits on, and
**otherwise a cleared environment** refilled from a short allow-list (`launch::inherited`): the
system and user folder variables, Unity's `ASSETSTORE_CACHE_PATH` and `LODESTASH_*` (never the
HTTP access token). An agent host's `ORT_DYLIB_PATH`, proxy, certificate, `WEBVIEW2_*` and `PATH`
variables do not reach the app (v2 spec §7).

On the person's own profile the launched app holds their single-instance lock under a windowless
event loop, so opening Lodestash normally while it runs opens *its* window rather than meeting a
held catalog ([`lodestash-desktop`'s README](../lodestash-desktop/README.md), ADR-0034).

## Build

```sh
cargo build -p lodestash-mcp --release
# → target/release/lodestash-mcp(.exe); install it beside lodestash-desktop(.exe)
```

Logs go to stderr and to a daily file beside the app's, `%LOCALAPPDATA%\Lodestash\logs\lodestash-mcp.<date>.log`
(the last seven kept, every line scrubbed of tokens and keys, a panic recorded — the desktop
README's "Logs"); never to stdout, the JSON-RPC channel. Under a `LODESTASH_*` override the file
stays inside that profile or is not written (`LODESTASH_LOGS_DIR` names a folder).
`RUST_LOG=lodestash_mcp=debug` for more.

## Register with a host

Use the absolute path of the built binary. Syntax checked against the CLIs' own `--help` on
2026-11-16 (Codex CLI 0.166.0, Claude Code 2.1.326).

**Codex** (`codex mcp add <NAME> [--env KEY=VALUE] -- <COMMAND>...`):

```sh
codex mcp add lodestash -- "C:\path\to\lodestash-mcp.exe"
# with an explicit app binary:
codex mcp add lodestash --env LODESTASH_APP="C:\path\to\lodestash-desktop.exe" -- "C:\path\to\lodestash-mcp.exe"
```

**Claude Code** (`claude mcp add [options] <name> <commandOrUrl> [args...]`; stdio is the default
transport, `-s user` makes it available in every project):

```sh
claude mcp add -s user lodestash -- "C:\path\to\lodestash-mcp.exe"
# with an explicit app binary:
claude mcp add lodestash -e LODESTASH_APP="C:\path\to\lodestash-desktop.exe" -- "C:\path\to\lodestash-mcp.exe"
```

**Any other stdio host** — the usual JSON shape:

```json
{
  "mcpServers": {
    "lodestash": {
      "command": "C:\\path\\to\\lodestash-mcp.exe",
      "args": [],
      "env": { "LODESTASH_APP": "C:\\path\\to\\lodestash-desktop.exe" }
    }
  }
}
```

**A destination's own token** ([ADR-0043](../../docs/decisions/ADR-0043-a-token-per-agent-destination.md)).
When Settings → MCP → FILE BYTES TO AGENTS gives this host's destination its own token
(**+ Own token**, then **⧉ Copy**), set it in the host's entry as `LODESTASH_DESTINATION_TOKEN`
(`--env` / `-e` / `"env"` as above). Every request then carries it and the app answers that
destination's byte consent alone; `get_server_info` names it (`agent_destination`). A value that
is not a usable token (under 32 characters, spaces, non-ASCII) stops the server before it starts;
one the app no longer holds — regenerated, revoked, its destination removed — is `unauthorized` on
every call. It is never passed to an app this server launches.

The app's own Settings → MCP allow-list and approval gates apply to every call (ENGINE-API §8.4):
a tool switched off there (ALLOWED ACTIONS) answers `tool_disabled` — it stays in `tools/list`,
since this server lists the catalog and cannot tell a host's cached list that it changed — and
gated tools wait for approval in the app.

## Streamable HTTP (`--http`)

Written 2026-11-22 (v2 P8; design, threat model and open questions in
[the plan](../../docs/superpowers/plans/2026-11-22-v2-p8-mcp-http.md)). The same tools, the same
forwarding to the app, over MCP's Streamable HTTP transport (revision **2025-11-25**) instead of
stdio — for several clients on this machine sharing one server. stdio stays the default and needs
none of this.

```sh
# A token of your own: 32+ visible ASCII characters (here 48 hex digits).
export LODESTASH_MCP_TOKEN="$(openssl rand -hex 24)"
lodestash-mcp --http          # port 4319; `--http <port>` for another, `--http 0` for any free one
# → prints http://127.0.0.1:4319/mcp, then serves until Ctrl-C or until its stdin closes
```

- **Loopback only.** It binds `127.0.0.1`; no option binds anything else.
- **No token, no server.** `LODESTASH_MCP_TOKEN` unset, shorter than 32 characters or containing
  spaces/non-ASCII → exit code 2, nothing bound. The server never mints, stores or prints a token,
  and an app it launches does not inherit it. (The app's Settings → MCP card starts this mode as
  the app's child and owns the token — UI-SPEC §11.5,
  [plan](../../docs/superpowers/plans/2026-11-22-v2-p8-mcp-settings.md); the card shows the token
  and the registration commands below. Run it by hand only when the app is not the one running it.)
- **The agent destinations' own tokens** (ADR-0043): `LODESTASH_MCP_DESTINATION_TOKENS`,
  comma-separated, each held to the same rule (one that is not → exit code 2). A host presenting
  one is admitted as one with the server's token is, and the token goes with each of its requests
  to the app (`X-Lodestash-Destination-Token`), which tells its destination apart by it. The app
  sets the list for the child it runs.
- **Every request**, before anything reads its body: `Host` must be `127.0.0.1:<port>` or
  `localhost:<port>` (else 421 — DNS rebinding), an `Origin`, if sent, must be `http://<that Host>`
  (else 403), and `Authorization: Bearer <token>` must be the server's token or one of the
  destinations' (else 401; every token is compared in full, in constant time, whichever matched). Then: only `POST /mcp`
  (other paths 404; GET/DELETE 405 — no sessions, no server stream), `MCP-Protocol-Version`
  2025-03-26/06-18/11-25 or absent (else 400), a body of at most 4 MiB (413), at most 32 requests
  in flight (503).
- **Stateless**: no `MCP-Session-Id`; each request is answered with one JSON object.
  `get_server_info` reports `mcp.transport: "http"`.
- **Leaving.** It exits when its stdin closes, so the child of a parent that died does not keep
  the port. Run it from a terminal, or give it a pipe that stays open; `< /dev/null` stops it at
  once.

Host registration (checked against the CLIs' `--help` on 2026-11-22: Claude Code 2.1.330, Codex
CLI 0.166.0):

```sh
claude mcp add --transport http lodestash http://127.0.0.1:4319/mcp --header "Authorization: Bearer $LODESTASH_MCP_TOKEN"
codex mcp add lodestash --url http://127.0.0.1:4319/mcp --bearer-token-env-var LODESTASH_MCP_TOKEN
```

A host given its destination's own token puts that token where `$LODESTASH_MCP_TOKEN` is above.

Anyone who can read the token (this user's environment, the host's config file) can call every
tool the app's allow-list leaves on — the same standing as `engine.json`'s token. A destination's
own token gives the same tools, and only that destination's bytes.

## Tests

`cargo test -p lodestash-mcp` — the built binary over real stdio JSON-RPC against today's `/v1`
router on a temp catalog (`tests/e2e.rs`), launching fake app executables (`tests/launch.rs`,
unit tests in `src/launch.rs` and `src/forward.rs`), `tools/list` against the catalog
(`tests/stdio.rs`), and the dependency rule (`tests/deps.rs`: no catalog, SQLite, engine or server
crate in the normal tree). The trust rules are tested against a raw listener that is *not* the app
(`tests/common/raw.rs`): a dead process's handshake gets no connection, a dropped request is sent
exactly once, another API version is sent nothing. `--http`'s door is tested in process
(`src/http.rs`: the server on an ephemeral loopback port, raw HTTP so `Host` and `Origin` can be
forged — rebinding hosts 421, foreign origins 403, missing or wrong tokens 401, unsupported
versions 400, oversized bodies 413, the in-flight cap 503, no session issued) and end to end
(`tests/http.rs`: the built binary's tools equal stdio's and are answered by the app; no token,
no server; it leaves when stdin closes). Every test points the server at a temp
`engine.json` and an app binary of its own; none touches the real handshake file.
