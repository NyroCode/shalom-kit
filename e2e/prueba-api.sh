#!/usr/bin/env bash
# Prueba completa de la API del Worker (local con `wrangler dev` o desplegado).
# Uso: BASE=http://127.0.0.1:8787 TOKEN=secreto ./e2e/prueba-api.sh
# OJO: crea pedidos de prueba (códigos que empiezan con PRUEBA-). No la corras contra datos reales sin revisarla.
set -uo pipefail
BASE="${BASE:-http://127.0.0.1:8787}"
TOKEN="${TOKEN:?Falta TOKEN}"
RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
fallas=0
ok() { if [ "$1" = "0" ]; then echo "✓ $2"; else echo "✗ $2"; fallas=$((fallas+1)); fi; }
api() { curl -s -H "Authorization: Bearer $TOKEN" -H 'content-type: application/json' "$@"; }
tiene() { grep -q -- "$1" <<<"$2"; echo $?; }

r=$(curl -s "$BASE/api/salud"); ok "$(tiene '"ok":true' "$r")" "salud responde sin token"
c=$(curl -s -o /dev/null -w '%{http_code}' "$BASE/api/pedidos"); ok "$([ "$c" = 401 ]; echo $?)" "sin token la API responde 401"
c=$(curl -s -o /dev/null -w '%{http_code}' -H 'Authorization: Bearer otro' "$BASE/api/pedidos"); ok "$([ "$c" = 401 ]; echo $?)" "con token equivocado responde 401"

r=$(api -X PUT --data-binary @"$RAIZ/datos/agencias.ejemplo.json" "$BASE/api/agencias"); ok "$(tiene '"agencias":5' "$r")" "carga el catálogo de agencias"
r=$(api "$BASE/api/agencias?q=zamacola"); ok "$(tiene 'EJ-002' "$r")" "busca agencia por texto"
r=$(api "$BASE/api/agencias?lat=-16.39&lng=-71.546"); ok "$(tiene '"id":"EJ-003"' "$r")" "busca agencia por cercanía"

CSV=$'codigo;documento;nombre;celular;agencia_id;paquete;clave;total;adelanto;detalle\nPRUEBA-1;45678912;Rosa Quispe;987654321;EJ-001;PAQUETE S;9812;89.90;30;polo\nPRUEBA-2;4123456;Ana;98765432;;PAQUETE M;1234;120;0;zapatillas'
r=$(api -X POST --data-binary "$CSV" -H 'content-type: text/csv' "$BASE/api/importar"); ok "$(tiene '"importados":2' "$r")" "importa pedidos desde CSV"
r=$(api -X POST --data-binary "$CSV" -H 'content-type: text/csv' "$BASE/api/importar"); ok "$(tiene 'ya existe' "$r")" "no sobrescribe pedidos al reimportar"
r=$(api "$BASE/api/pedidos/PRUEBA-2"); ok "$(tiene 'Celular inválido' "$r")" "explica los problemas de un pedido"
r=$(api "$BASE/api/lote"); ok "$(tiene '"archivos":\[\["PRUEBA-1"\]\]' "$r")" "arma el lote solo con los pedidos listos"

c=$(api -o /dev/null -w '%{http_code}' -X POST -d '{"estado":"entregado"}' "$BASE/api/pedidos/PRUEBA-1/estado"); ok "$([ "$c" = 409 ]; echo $?)" "rechaza un salto de estado imposible (409)"
c=$(api -o /dev/null -w '%{http_code}' -X POST -d '{"numero":"12","codigo":"X"}' "$BASE/api/pedidos/PRUEBA-1/guia"); ok "$([ "$c" = 400 ]; echo $?)" "rechaza una guía mal escrita"
r=$(api -X POST -d '{"numero":"104167642","codigo":"9dpk"}' "$BASE/api/pedidos/PRUEBA-1/guia"); ok "$(tiene '"estado":"guia_creada"' "$r")" "registra la guía"
r=$(api -X POST -d '{"estado":"en_destino"}' "$BASE/api/pedidos/PRUEBA-1/estado"); ok "$(tiene '"estado":"en_destino"' "$r")" "pasa a en destino"
r=$(api "$BASE/api/alertas"); ok "$(tiene 'avisar_llegada' "$r")" "alerta de avisar la llegada"; ok "$(tiene 'saldo_pendiente' "$r")" "alerta de saldo pendiente"
r=$(api "$BASE/api/pedidos/PRUEBA-1/mensaje"); ok "$(tiene 'en_destino_con_saldo' "$r")" "el mensaje pide el saldo antes de pasar la clave"
r=$(api -X POST -d '{"movimientos":[{"id":"Y1","monto":59.9,"nota":"saldo PRUEBA-1"}]}' "$BASE/api/conciliar"); ok "$(tiene '"codigo":"PRUEBA-1"' "$r")" "cruza el pago con el pedido"
r=$(api -X POST -d '{"monto":59.9,"medio":"yape","referencia":"Y1"}' "$BASE/api/pedidos/PRUEBA-1/pago"); ok "$(tiene '"medio":"yape"' "$r")" "registra el pago"
r=$(api "$BASE/api/pedidos/PRUEBA-1/mensaje"); ok "$(tiene 'clave 9812' "$r")" "con el saldo pagado el mensaje incluye la clave"
r=$(api -X POST "$BASE/api/pedidos/PRUEBA-1/avisado"); r=$(api "$BASE/api/alertas"); ok "$(tiene 'avisar_llegada' "$r" | grep -q 1; echo $?)" "tras avisar, ya no pide avisar"
c=$(api -o /dev/null -w '%{http_code}' "$BASE/api/no-existe"); ok "$([ "$c" = 404 ]; echo $?)" "ruta desconocida responde 404"

echo; [ $fallas = 0 ] && echo "Todo pasó." || echo "$fallas comprobación(es) fallaron."
exit $fallas
