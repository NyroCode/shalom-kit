# shalom-worker

Sirve el asistente web (carpeta `web/`) y una API con base de datos D1 en Cloudflare Workers, con una revisión diaria de plazos.

## Desplegar en tu cuenta

Necesitas: Rust con `wasm32-unknown-unknown`, `cargo install worker-build`, Node y una cuenta de Cloudflare.

```bash
./scripts/construir-web.sh                         # desde la raíz del repo
cd crates/shalom-worker
npx wrangler login
npx wrangler d1 create shalom-kit                  # copia el database_id en wrangler.toml
npx wrangler d1 execute shalom-kit --remote --file schema.sql
npx wrangler secret put API_TOKEN                  # una clave larga; la pide la API
npx wrangler deploy
```

Para usar tu dominio, descomenta `routes` en `wrangler.toml` (por ejemplo `shalom.tudominio.com`) sin moverla de su lugar: debe quedar antes de cualquier `[sección]`. El dominio debe estar en la misma cuenta de Cloudflare.

Si tu dominio ya tiene una ruta comodín (`*.tudominio.com/*`) que manda los subdominios a otro Worker, esa ruta gana sobre el dominio de shalom-kit. Crea en la zona una ruta `shalom.tudominio.com/*` **sin Worker**: así ese nombre sale del comodín y no tocas tu otra app.

Si `worker-build` se queda dando vueltas en el paso de `wasm-opt`, cambia el build a `worker-build --release --no-opt`.

## Probar en tu computadora

```bash
echo 'API_TOKEN=secreto-de-prueba' > .dev.vars
npx wrangler d1 execute shalom-kit --local --file schema.sql
npx wrangler dev
# en otra terminal, desde la raíz:
BASE=http://127.0.0.1:8787 TOKEN=secreto-de-prueba ./e2e/prueba-api.sh
# el agente de punta a punta (necesita Chrome y cargo build -p shalom-cli):
BASE=http://127.0.0.1:8787 TOKEN=secreto-de-prueba CHROMIUM=/ruta/a/chrome ./e2e/prueba-agente.sh
```

## API

Todo `/api/*` menos `/api/salud` pide `Authorization: Bearer <API_TOKEN>`.

| Método | Ruta | Qué hace |
|---|---|---|
| GET | `/api/salud` | Responde si está vivo |
| POST | `/api/importar` | Sube tu CSV de pedidos (no sobrescribe los que ya existen) |
| GET | `/api/pedidos?estado=` | Lista pedidos |
| POST | `/api/pedidos` | Crea o actualiza pedidos en JSON |
| GET | `/api/pedidos/:codigo` | Un pedido y sus problemas |
| POST | `/api/pedidos/:codigo/guia` | Registra número y código del ticket |
| POST | `/api/pedidos/:codigo/estado` | Cambia el estado (`en_transito`, `en_destino`, `entregado`, `retorno`...) |
| POST | `/api/pedidos/:codigo/pago` | Registra un pago |
| GET | `/api/pedidos/:codigo/mensaje` | Texto y enlace de WhatsApp para el estado actual |
| POST | `/api/pedidos/:codigo/avisado` | Marca que ya avisaste la llegada |
| GET | `/api/alertas` | Qué hacer hoy |
| GET | `/api/lote` | Cómo se partiría la carga masiva |
| PUT | `/api/agencias` | Carga el catálogo (JSON o CSV) |
| GET | `/api/agencias?q=` o `?lat=&lng=` | Busca agencias |
| POST | `/api/conciliar` | Cruza movimientos con saldos |
| GET | `/api/agente` | Si el agente de la PC de la tienda está conectado |
| POST | `/api/trabajos` | Deja un trabajo al agente y espera hasta 25 s el resultado |
| GET | `/api/trabajos/:id` | Estado y resultado de un trabajo |
| POST | `/api/rastrear` | Rastrea una guía con el agente (y anota el estado si es de un pedido) |
| GET | `/api/cotizar/shalom?origen=&destino=&aereo=1` | Precio real de Shalom con el agente |
| GET | `/api/agente/trabajo` | Solo para el agente: toma el trabajo más antiguo (204 si no hay) |
| POST | `/api/agente/trabajo/:id` | Solo para el agente: devuelve el resultado |

Si pones `WEBHOOK_ALERTAS` en `wrangler.toml`, el cron diario (8:00 de Lima) manda ahí las alertas, por ejemplo a n8n.

## Funciones extra

Ninguna entra a tu cuenta de Shalom Pro.

- **Webhook firmado:** `PUT /api/webhooks` con `{"url": "https://..."}` devuelve un `secreto` (se muestra una vez). Cada cambio de estado de un pedido manda un POST JSON con el evento `pedido.estado_cambiado` y la cabecera `X-Shalom-Kit-Signature: t=<segundos>,v1=<HMAC-SHA256 hex de "t.cuerpo">`. Usa `id_evento` para no procesar dos veces. `GET /api/webhooks/entregas` muestra los últimos envíos y fallos; `POST /api/webhooks/prueba` manda uno de prueba; `DELETE /api/webhooks` lo apaga. El webhook diario de alertas (`WEBHOOK_ALERTAS`) sigue igual.
- **Rótulo:** `GET /api/pedidos/{codigo}/rotulo?origen=<tu agencia>` devuelve un PDF A6 sin la clave de recojo. No es el rótulo oficial de Shalom.
- **Agencias por lugar:** `GET /api/agencias/ubigeo` y `GET /api/agencias?departamento=&provincia=&distrito=`.
- **Tarifas de referencia:** `PUT /api/tarifas` con tu tabla (formato en `datos/tarifas.ejemplo.json`, cuyos precios son inventados), `GET /api/cotizar?paquete=PAQUETE%20S&origen=<id>&destino=<id>`, `DELETE /api/tarifas`.
- **DNI:** pon `DNI_API_URL` (con `{dni}`) en `wrangler.toml` y `npx wrangler secret put DNI_TOKEN` con el token de un servicio de consulta que contrates. `GET /api/dni/{dni}` responde 501 mientras no esté configurado.
- **Rastreo en lote:** corre en tu computadora (necesita Chrome): `shalom-kit rastrear-lote guias.csv --api https://shalom.tudominio.com --token $TOKEN`. Rastrea hasta 50 guías, para si Shalom pide captcha, y anota en la API los cambios de estado (que disparan el webhook).

## Cola de trabajos para el agente

Rastrear en la página de Shalom, la tarifa real y Shalom Pro necesitan Chrome, y un Worker no
puede abrirlo. Esas tareas quedan en la tabla `trabajos` y las hace `shalom-kit agente` en la
PC de la tienda. Protocolo y tipos de trabajo: `docs/agente.md`.

- Un trabajo pendiente que nadie toma en 15 minutos pasa a `error` (`sin_agente`); uno tomado
  que no vuelve en 10 minutos, también (`sin_respuesta`). Los terminados se borran a los 7 días.
- Cuando el resultado lo amerita, la API lo anota sola y eso dispara el webhook: el rastreo
  cambia el estado del pedido de esa guía (si es un cambio posible), el catálogo oficial
  reemplaza el de agencias si se pidió `guardar`, y un lote registrado en Shalom Pro le pone a
  cada pedido su N° de orden (se cruzan por documento). Lo anotado va en `resultado.aplicado`.
- La presencia del agente se guarda en `ajustes` (clave `agente`).

Si ya tenías la base creada, vuelve a correr `schema.sql` (agrega las tablas `ajustes`, `entregas_webhook` y `trabajos`; no borra nada).
