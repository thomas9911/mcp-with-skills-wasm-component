# mcp-with-skills-wasm-component

An MCP server packaged as a `wasi:http` WebAssembly component (`wasm32-wasip2`). It serves skills
through the [MCP skills extension](https://modelcontextprotocol.io/extensions/skills/overview)
(`io.modelcontextprotocol/skills`) and protects the endpoint with a placeholder OAuth flow.
It runs under `wasmtime serve` and any other `wasi:http` host such as wasmCloud.

## Quick start

Requires Rust with the `wasm32-wasip2` target and [`wasmtime`](https://wasmtime.dev).

```bash
rustup target add wasm32-wasip2
./run.sh                 # builds, then serves on 127.0.0.1:8080
./run.sh 0.0.0.0:9000    # custom address
cargo test               # unit tests run natively
```

### Use it from Claude Code

`.mcp.json` registers the server as `skills-wasm` at `http://127.0.0.1:8080/`.

1. Start `./run.sh`.
2. In `claude`, open `/mcp`, choose `skills-wasm` and sign in. The placeholder login completes by itself.
3. Skills appear as `/skills-wasm:<skill>`.

Claude Code only loads skills from MCP servers with v2.1.331+, protocol revision `2026-07-28`, and, on
Team/Enterprise plans, `disableDirectMcpSkills: false` in managed settings. See
[Use skills from MCP servers](https://code.claude.com/docs/en/mcp#use-skills-from-mcp-servers).

## Adding a skill

Create `skills/<name>/SKILL.md`, plus any supporting files, and rebuild. Skills are embedded in the
component at build time.

```
skills/code-review/
├── SKILL.md              # YAML frontmatter with `name` (= directory name) and `description`
└── references/checklist.md
```

- Every file must be UTF-8 text. An invalid skill (missing frontmatter, name mismatch, binary file) makes
  the skill methods return `-32603`.
- Files are served as `skill://<name>/<path>` with a SHA-256 digest and byte size in the `skills/list` manifest.
- `skills/example-skill/` is a working sample.

## Endpoints

| Request | Purpose |
| --- | --- |
| `POST /` (any other path) | One JSON-RPC message per request; notifications return `202` |
| `GET /.well-known/oauth-protected-resource` | OAuth resource metadata |
| `GET /.well-known/oauth-authorization-server` | OAuth server metadata |
| `POST /register` | Dynamic client registration |
| `GET /authorize` | Auto-approves and redirects with a code |
| `POST /token` | Code (PKCE S256) and refresh token exchange |

JSON-RPC methods: `initialize` (legacy), `server/discover`, `ping`, `tools/list`, `tools/call` (a sample `echo` tool),
`skills/list`, `skills/get`, `resources/list`, `resources/read`, `resources/directory/read`.

Requests that carry `_meta["io.modelcontextprotocol/protocolVersion"]` are checked against the supported
revision (`2026-07-28`); a wrong version, malformed `_meta`, or mismatching `MCP-Protocol-Version` /
`Mcp-Method` header gets a `400`. Requests without version information are served as legacy requests.

## Placeholder OAuth

`src/oauth.rs` implements the OAuth 2.1 endpoints so MCP clients can complete their login flow.
It is stateless: every client is registered, every user is logged in, and the access token is the fixed
string `placeholder-access-token`. The MCP endpoint answers `401` with a `WWW-Authenticate` header
until it receives `Authorization: Bearer placeholder-access-token`.

**There is no real authentication.** Anyone can obtain a token, and `/authorize` redirects to any
http(s) URL. Replace it before exposing the component.

## Layout

| File | Responsibility |
| --- | --- |
| `src/http.rs` | WASI HTTP entry point (wasm only): routing, auth check, headers |
| `src/oauth.rs` | Placeholder OAuth endpoints |
| `src/protocol.rs` | Protocol version and header validation |
| `src/server.rs` | JSON-RPC dispatch and discovery |
| `src/skills_api.rs` | `skills/*` and resource methods |
| `src/registry.rs` | Embedded skills: loading, validation, digests |
| `src/tools.rs` | Tools |
| `src/rpc.rs` | JSON-RPC envelope and error codes |

## Limits

- `skills/list` has no pagination; `ttlMs` is fixed.
- Skill files must be UTF-8 text.
