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

Si pones `WEBHOOK_ALERTAS` en `wrangler.toml`, el cron diario (8:00 de Lima) manda ahí las alertas, por ejemplo a n8n.
