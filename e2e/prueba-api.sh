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

# Webhook: solo si no hay uno real configurado (no se toca el de la tienda).
r=$(api "$BASE/api/webhooks"); WEBHOOK_PRUEBA=0
if tiene '"configurado":false' "$r" | grep -q 0; then
  c=$(api -o /dev/null -w '%{http_code}' -X PUT -d '{"url":"http://inseguro.example"}' "$BASE/api/webhooks"); ok "$([ "$c" = 400 ]; echo $?)" "webhook: rechaza una URL sin https"
  r=$(api -X PUT -d '{"url":"https://shalom-kit-prueba.invalid/avisos"}' "$BASE/api/webhooks"); ok "$(grep -qE '"secreto":"[0-9a-f]{64}"' <<<"$r"; echo $?)" "webhook: se configura y entrega un secreto"
  r=$(api "$BASE/api/webhooks"); ok "$( (tiene '"configurado":true' "$r" | grep -q 0) && ! grep -q secreto <<<"$r"; echo $?)" "webhook: la consulta no vuelve a mostrar el secreto"
  WEBHOOK_PRUEBA=1
else
  echo "· hay un webhook real configurado: me salto sus pruebas para no tocarlo"
fi

c=$(api -o /dev/null -w '%{http_code}' -X POST -d '{"estado":"entregado"}' "$BASE/api/pedidos/PRUEBA-1/estado"); ok "$([ "$c" = 409 ]; echo $?)" "rechaza un salto de estado imposible (409)"
c=$(api -o /dev/null -w '%{http_code}' -X POST -d '{"numero":"12","codigo":"X"}' "$BASE/api/pedidos/PRUEBA-1/guia"); ok "$([ "$c" = 400 ]; echo $?)" "rechaza una guía mal escrita"
r=$(api -X POST -d '{"numero":"104167642","codigo":"9dpk"}' "$BASE/api/pedidos/PRUEBA-1/guia"); ok "$(tiene '"estado":"guia_creada"' "$r")" "registra la guía"
r=$(api -X POST -d '{"estado":"en_destino"}' "$BASE/api/pedidos/PRUEBA-1/estado"); ok "$(tiene '"estado":"en_destino"' "$r")" "pasa a en destino"
if [ $WEBHOOK_PRUEBA = 1 ]; then
  r=$(api "$BASE/api/webhooks/entregas"); ok "$(tiene 'pedido.estado_cambiado:PRUEBA-1:en_destino' "$r")" "webhook: cada cambio de estado intenta un aviso y queda anotado"
fi
r=$(curl -s -H "Authorization: Bearer $TOKEN" "$BASE/api/pedidos/PRUEBA-1/rotulo?origen=EJEMPLO%20Cayma"); ok "$( [[ "$r" == %PDF* ]] && grep -q 104167642 <<<"$r" && ! grep -q 9812 <<<"$r"; echo $?)" "rótulo en PDF con la guía y sin la clave"
r=$(api "$BASE/api/agencias/ubigeo"); ok "$( (tiene '"Cerro Colorado"' "$r" | grep -q 0) && ! grep -q Cusco <<<"$r"; echo $?)" "ubigeo con los lugares que reciben envíos"
r=$(api "$BASE/api/agencias?departamento=arequipa&distrito=cayma"); ok "$(tiene '"id":"EJ-003"' "$r")" "filtra agencias por lugar"
TARIFAS_PRUEBA=0
if [ "$(api "$BASE/api/tarifas")" = "null" ]; then
  TARIFAS_PRUEBA=1
  r=$(api -X PUT --data-binary @"$RAIZ/datos/tarifas.ejemplo.json" "$BASE/api/tarifas"); ok "$(tiene '"filas":18' "$r")" "carga la tabla de tarifas"
  r=$(api "$BASE/api/cotizar?paquete=PAQUETE%20S&origen=EJ-003&destino=EJ-004"); ok "$( (tiene '"precio":22' "$r" | grep -q 0) && grep -q EJEMPLO <<<"$r"; echo $?)" "cotiza con precio de referencia y avisa que es ejemplo"
else
  echo "· hay una tabla de tarifas real: me salto sus pruebas para no tocarla"
fi
c=$(api -o /dev/null -w '%{http_code}' "$BASE/api/dni/45678912"); ok "$([ "$c" = 501 ] || [ "$c" = 200 ] || [ "$c" = 404 ]; echo $?)" "consulta de DNI responde (501 si no está configurada)"
r=$(api "$BASE/api/alertas"); ok "$(tiene 'avisar_llegada' "$r")" "alerta de avisar la llegada"; ok "$(tiene 'saldo_pendiente' "$r")" "alerta de saldo pendiente"
r=$(api "$BASE/api/pedidos/PRUEBA-1/mensaje"); ok "$(tiene 'en_destino_con_saldo' "$r")" "el mensaje pide el saldo antes de pasar la clave"
r=$(api -X POST -d '{"movimientos":[{"id":"Y1","monto":59.9,"nota":"saldo PRUEBA-1"}]}' "$BASE/api/conciliar"); ok "$(tiene '"codigo":"PRUEBA-1"' "$r")" "cruza el pago con el pedido"
r=$(api -X POST -d '{"monto":59.9,"medio":"yape","referencia":"Y1"}' "$BASE/api/pedidos/PRUEBA-1/pago"); ok "$(tiene '"medio":"yape"' "$r")" "registra el pago"
r=$(api "$BASE/api/pedidos/PRUEBA-1/mensaje"); ok "$(tiene 'clave 9812' "$r")" "con el saldo pagado el mensaje incluye la clave"
r=$(api -X POST "$BASE/api/pedidos/PRUEBA-1/avisado"); r=$(api "$BASE/api/alertas"); ok "$(tiene 'avisar_llegada' "$r" | grep -q 1; echo $?)" "tras avisar, ya no pide avisar"
# MCP: lo mismo desde una IA (docs/ia.md).
mcp() { api -X POST -H 'accept: application/json, text/event-stream' -d "$1" "$BASE/api/mcp"; }
c=$(curl -s -o /dev/null -w '%{http_code}' -X POST -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' "$BASE/api/mcp"); ok "$([ "$c" = 401 ]; echo $?)" "MCP sin token responde 401"
r=$(mcp '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"prueba","version":"1"}}}'); ok "$(tiene '"name":"shalom-kit"' "$r")" "MCP: initialize"
c=$(api -o /dev/null -w '%{http_code}' -X POST -d '{"jsonrpc":"2.0","method":"notifications/initialized"}' "$BASE/api/mcp"); ok "$([ "$c" = 202 ]; echo $?)" "MCP: una notificación responde 202"
r=$(mcp '{"jsonrpc":"2.0","id":2,"method":"tools/list"}'); ok "$(tiene '"agregar_pedidos"' "$r")" "MCP: lista las herramientas"
r=$(mcp '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"agregar_pedidos","arguments":{"csv":"codigo;documento;celular;agencia_id;paquete;clave;total;adelanto\nPRUEBA-3;45678913;987654323;EJ-003;PAQUETE S;5830;120;0"}}}'); ok "$(tiene '"agregados":1' "$r")" "MCP: agrega un pedido desde CSV"
r=$(mcp '{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"cambiar_estado","arguments":{"codigo":"PRUEBA-3","estado":"guia_creada"}}}')
r=$(mcp '{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"cambiar_estado","arguments":{"codigo":"PRUEBA-3","estado":"en_destino"}}}'); ok "$(tiene 'en_destino' "$r")" "MCP: cambia el estado"
r=$(mcp '{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"mensaje_whatsapp","arguments":{"codigo":"PRUEBA-3"}}}'); ok "$( (tiene '120.00' "$r" | grep -q 0) && ! grep -q 5830 <<<"$r"; echo $?)" "MCP: con adelanto 0 el mensaje cobra y no pasa la clave"
r=$(mcp '{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"revisar_pedidos","arguments":{}}}'); ok "$(tiene 'PRUEBA-2' "$r")" "MCP: revisa los pedidos"
if [ $TARIFAS_PRUEBA = 1 ]; then
  r=$(mcp '{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"cotizar","arguments":{"paquete":"PAQUETE S","origen":"EJ-003","destino":"EJ-004"}}}'); ok "$(tiene '"precio":22' "$r")" "MCP: cotiza"
  r=$(api -X DELETE "$BASE/api/tarifas"); ok "$(tiene '"borrado":true' "$r")" "borra la tabla de tarifas de prueba"
fi
r=$(mcp '{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"agencias_en_lugar","arguments":{"departamento":"Lima"}}}'); ok "$(tiene 'EJ-004' "$r")" "MCP: agencias por lugar"
r=$(mcp '{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"no_existe","arguments":{}}}'); ok "$(tiene '"isError":true' "$r")" "MCP: herramienta desconocida da error claro"
if [ $WEBHOOK_PRUEBA = 1 ]; then
  r=$(api -X DELETE "$BASE/api/webhooks"); ok "$(tiene '"configurado":false' "$r")" "webhook: se borra el de prueba"
fi
c=$(api -o /dev/null -w '%{http_code}' "$BASE/api/no-existe"); ok "$([ "$c" = 404 ]; echo $?)" "ruta desconocida responde 404"

echo; [ $fallas = 0 ] && echo "Todo pasó." || echo "$fallas comprobación(es) fallaron."
exit $fallas
