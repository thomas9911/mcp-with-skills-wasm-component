#!/usr/bin/env bash
# Builds the component and serves it with wasmtime. Usage: ./run.sh [addr] (default 127.0.0.1:8080)
cd "$(dirname "$0")"

addr="${1:-127.0.0.1:8080}"

cargo build --target wasm32-wasip2 --release
exec wasmtime serve -Scli --addr "$addr" target/wasm32-wasip2/release/mcp_with_skills_wasm_component.wasm
