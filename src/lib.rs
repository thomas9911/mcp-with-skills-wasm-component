//! MCP server as a WASI HTTP component, with the MCP skills extension.

pub mod oauth;
pub mod protocol;
mod registry;
mod rpc;
pub mod server;
mod skills_api;
mod tools;

#[cfg(target_arch = "wasm32")]
mod http;
