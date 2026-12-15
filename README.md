# mcp-with-skills-wasm-component

MCP server as a `wasi:http` component (wasmCloud / `wasmtime serve`) that implements the
[MCP skills extension](https://modelcontextprotocol.io/extensions/skills/overview)
(`io.modelcontextprotocol/skills`).

- `POST` one JSON-RPC message per request; notifications return `202`.
- Methods: `initialize`, `server/discover`, `ping`, `tools/list`, `tools/call`,
  `skills/list`, `skills/get`, `resources/list`, `resources/read`, `resources/directory/read`.
- Placeholder OAuth (`src/oauth.rs`): every client is registered and every user is logged in.
  Serves `/.well-known/oauth-protected-resource`, `/.well-known/oauth-authorization-server`, `/register`,
  `/authorize` (auto-approves) and `/token` (checks the PKCE S256 verifier). The MCP endpoint answers `401`
  with `WWW-Authenticate` until it gets `Authorization: Bearer placeholder-access-token`.
  There is no real authentication: replace it before exposing the component.
- Skills live in `skills/<name>/SKILL.md` (+ supporting UTF-8 text files) and are embedded at build time.
  Frontmatter needs `name` (equal to the directory name) and `description`. Served as `skill://<name>/<path>`
  with SHA-256 digests and sizes in the manifest.

```bash
cargo test
cargo build --target wasm32-wasip2 --release
wasmtime serve -Scli --addr 127.0.0.1:8080 target/wasm32-wasip2/release/mcp_with_skills_wasm_component.wasm
```
