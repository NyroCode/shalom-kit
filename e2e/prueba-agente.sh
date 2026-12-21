#!/usr/bin/env bash
# Prueba de punta a punta del agente: API (wrangler dev) → cola → `shalom-kit agente` con
# Chrome real → copias locales de las páginas de Shalom → resultado en la API.
# Uso: BASE=http://127.0.0.1:8787 TOKEN=secreto CHROMIUM=/ruta/a/chrome ./e2e/prueba-agente.sh
# Necesita el binario (cargo build -p shalom-cli), node, curl y jq. Crea pedidos PRUEBA-AG-*.
# No la corras contra tu API real: el agente de prueba tomaría trabajos reales.
set -uo pipefail
BASE="${BASE:-http://127.0.0.1:8787}"
TOKEN="${TOKEN:?Falta TOKEN}"
CHROMIUM="${CHROMIUM:?Falta CHROMIUM (ruta a Chrome)}"
RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${SHALOM_KIT:-$RAIZ/target/debug/shalom-kit}"
PAGINAS="$RAIZ/crates/shalom-rastreo/tests/paginas"
fallas=0
ok() { if [ "$1" = "0" ]; then echo "✓ $2"; else echo "✗ $2"; fallas=$((fallas+1)); fi; }
api() { curl -s -H "Authorization: Bearer $TOKEN" -H 'content-type: application/json' "$@"; }

[ -x "$BIN" ] || { echo "Falta el binario $BIN (cargo build -p shalom-cli)"; exit 2; }
AG=$(api "$BASE/api/agente")
if [ "$(jq -r .conectado <<<"$AG")" = "true" ] && [ "$(jq -r .version <<<"$AG")" != "prueba-e2e" ]; then
  echo "Hay un agente real conectado: no corro esta prueba para no quitarle trabajos."; exit 2
fi

# Copias de las páginas de Shalom en un puerto libre.
PUERTO_FILE=$(mktemp)
node -e '
const http = require("http"), fs = require("fs"), path = require("path");
const dir = process.argv[1];
const rutas = { "/tarifas/": "tarifas.html", "/tarifas/detalle": "tarifas.html", "/agencias": "agencias.html", "/rastrea": "rastrea.html" };
const s = http.createServer((q, r) => { const f = rutas[q.url.split("?")[0]]; if (!f) { r.writeHead(404); return r.end(); } r.writeHead(200, { "content-type": "text/html; charset=utf-8" }); r.end(fs.readFileSync(path.join(dir, f))); });
s.listen(0, "127.0.0.1", () => fs.writeFileSync(process.argv[2], String(s.address().port)));
' "$PAGINAS" "$PUERTO_FILE" &
SERVIDOR=$!
for _ in $(seq 50); do [ -s "$PUERTO_FILE" ] && break; sleep 0.1; done
P=$(cat "$PUERTO_FILE")
export SHALOM_URL_TARIFAS="http://127.0.0.1:$P/tarifas/" SHALOM_URL_RASTREO="http://127.0.0.1:$P/rastrea" SHALOM_URL_AGENCIAS="http://127.0.0.1:$P/agencias"

LOG=$(mktemp)
CHROME="$CHROMIUM" "$BIN" agente --api "$BASE" --token "$TOKEN" >"$LOG" 2>&1 &
AGENTE=$!
limpiar() { kill "$AGENTE" "$SERVIDOR" 2>/dev/null; wait "$AGENTE" "$SERVIDOR" 2>/dev/null; rm -f "$PUERTO_FILE"; }
trap limpiar EXIT

conectado=1
for _ in $(seq 40); do [ "$(api "$BASE/api/agente" | jq -r .conectado)" = "true" ] && { conectado=0; break; }; sleep 0.5; done
ok "$conectado" "el agente se conecta a la API"

r=$(api "$BASE/api/cotizar/shalom?origen=Arequipa&destino=Cusco")
ok "$([ "$(jq -r .estado <<<"$r")" = listo ]; echo $?)" "tarifa real: la API la pide y el agente la trae"
ok "$([ "$(jq -r '.resultado.precios[] | select(.paquete=="PAQUETE S") | .precio' <<<"$r")" = 12 ]; echo $?)" "tarifa real: PAQUETE S a S/ 12 desde Av Parra 379"

CODIGO="PRUEBA-AG-$(date +%s)"
CSV=$'codigo;documento;nombre;celular;agencia_id;paquete;clave;total;adelanto;detalle\n'"$CODIGO"$';45678918;Rosa Quispe;987654321;EJ-001;PAQUETE S;9812;89.90;30;polo'
api -X POST --data-binary "$CSV" -H 'content-type: text/csv' "$BASE/api/importar" >/dev/null
api -X POST -d '{"numero":"104167642","codigo":"9dpk"}' "$BASE/api/pedidos/$CODIGO/guia" >/dev/null
r=$(api -X POST -d '{"numero":"104167642","codigo":"9dpk"}' "$BASE/api/rastrear")
ok "$([ "$(jq -r .resultado.estado <<<"$r")" = en_destino ]; echo $?)" "rastreo: el agente lee 'En destino' en la página"
r=$(api "$BASE/api/pedidos/$CODIGO")
ok "$(grep -q '"estado":"en_destino"' <<<"$r"; echo $?)" "rastreo: la API pasa el pedido a en_destino"

r=$(api -X POST -d '{"tipo":"pro_pendientes","datos":{},"esperar":25}' "$BASE/api/trabajos")
ok "$([ "$(jq -r .codigo <<<"$r")" = sin_sesion ]; echo $?)" "Shalom Pro sin --pro: responde sin_sesion"

r=$(api -X POST -d '{"tipo":"agencias_oficiales","datos":{},"esperar":0}' "$BASE/api/trabajos"); id=$(jq -r .id <<<"$r")
estado=""
for _ in $(seq 120); do r=$(api "$BASE/api/trabajos/$id"); estado=$(jq -r .estado <<<"$r"); [ "$estado" = listo ] || [ "$estado" = error ] && break; sleep 2; done
ok "$([ "$(jq -r .resultado.total <<<"$r")" = 4 ]; echo $?)" "agencias oficiales: lee las 4 agencias de la copia"
ok "$([ "$(jq -r '.resultado.agencias[] | select(.nombre=="Zamacola") | .distrito' <<<"$r")" = "Cerro Colorado" ]; echo $?)" "agencias oficiales: ubica Zamacola en Cerro Colorado"

if [ "$fallas" -gt 0 ]; then echo "--- registro del agente ---"; cat "$LOG"; echo "$fallas fallas."; exit 1; fi
echo "Todo pasó."
