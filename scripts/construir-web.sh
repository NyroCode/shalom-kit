#!/usr/bin/env bash
# Compila el núcleo a WebAssembly y deja la web lista en web/ (carpeta pkg/ y datos/).
# Requisitos: rustup target add wasm32-unknown-unknown; cargo install wasm-bindgen-cli --version 0.2.130
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build -p shalom-web --target wasm32-unknown-unknown --release
wasm-bindgen --target web --no-typescript --out-dir web/pkg target/wasm32-unknown-unknown/release/shalom_web.wasm
if command -v wasm-opt >/dev/null; then wasm-opt -Oz -o web/pkg/shalom_web_bg.wasm web/pkg/shalom_web_bg.wasm; fi
mkdir -p web/datos
cp datos/agencias.ejemplo.json datos/pedidos.ejemplo.csv datos/movimientos.ejemplo.csv datos/tarifas.ejemplo.json web/datos/
echo "Web lista en web/ ($(du -h web/pkg/shalom_web_bg.wasm | cut -f1) de WebAssembly)."
