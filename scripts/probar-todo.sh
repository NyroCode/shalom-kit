#!/usr/bin/env bash
# Corre todas las pruebas. Úsalo antes de cada commit.
# Opcional: CHROMIUM=/ruta/a/chrome para la prueba en navegador y el rastreo con Chrome real.
set -euo pipefail
cd "$(dirname "$0")/.."
echo "== estilo"; cargo fmt --all -- --check
echo "== clippy"; cargo clippy --workspace --all-targets -- -D warnings
echo "== pruebas de Rust"; CHROME="${CHROMIUM:-${CHROME:-}}" cargo test --workspace
echo "== Worker (wasm)"; (cd crates/shalom-worker && cargo fmt -- --check && cargo clippy --target wasm32-unknown-unknown -- -D warnings)
echo "== web"; ./scripts/construir-web.sh
if [ -n "${CHROMIUM:-}" ]; then
  echo "== navegador"
  (cd e2e && npm install --no-audit --no-fund >/dev/null && CHROMIUM="$CHROMIUM" node prueba-completa.mjs)
else
  echo "== navegador: saltado (define CHROMIUM=/ruta/a/chrome para correrlo)"
fi
echo "Todo pasó."
