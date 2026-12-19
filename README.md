# shalom-kit

Kit open source (MIT) para tiendas que envían por **Shalom** en Perú. Resuelve el trabajo de todos los días que hoy se hace a mano o se paga cada mes:

- **Validar pedidos** antes de subirlos: DNI, RUC con dígito verificador, celular, agencia y clave de recojo (Shalom rechaza claves consecutivas como `1234`).
- **Elegir la agencia correcta** por lo que escribió el cliente ("shalom de zamácola") o por cercanía.
- **Armar la carga masiva**: rellena la plantilla oficial de Shalom Pro, como máximo 50 envíos por archivo y 10 por destinatario, separa lo incompleto y señala posibles pedidos duplicados.
- **Controlar plazos**: guía sin dejar en agencia, aviso de llegada, horas de almacén gratis, riesgo de abandono y "entregados" que huelen a retorno.
- **Avisar por WhatsApp** con enlaces `wa.me`: abres el enlace y tocas Enviar. Sin API de pago y sin mensajes automáticos.
- **Cuadrar cobros**: cruza yapeos o transferencias con los saldos pendientes. Lo dudoso no lo adivina: te lo muestra.
- **Rastreo opcional** en la página pública de Shalom con un navegador real. No inicia sesión y no resuelve captchas.

Corre en tu computadora (CLI) o en **Cloudflare Workers + D1** (API, panel y revisión diaria de plazos).

> **No es oficial.** Shalom Empresarial S.A.C. no tiene API pública. Este kit no está afiliado a Shalom. Lee [docs/limites.md](docs/limites.md) antes de automatizar nada contra la web de Shalom.

## Por qué existe

Hay servicios que cobran de S/ 19.90 a S/ 399 al mes por rastrear guías o mandar avisos, y casi todos te piden la contraseña de tu Shalom Pro. Por los términos de Shalom, si un tercero usa tu cuenta, el riesgo es tuyo. Este kit corre en tu propia infraestructura: tus datos y tu contraseña no salen de ahí. Además, lo que más tiempo quita (validar, elegir agencia, armar el Excel, avisar, controlar plazos, cuadrar cobros) **no necesita** la API cerrada de Shalom.

La investigación completa está en [investigacion.md](investigacion.md).

## Empezar

Necesitas Node 20 o superior.

```bash
npm install
npm run build
npm test
```

### 1. Catálogo de agencias

El kit trae `datos/agencias.ejemplo.json`, con 5 agencias de **ejemplo** (no son reales). Para usarlo de verdad, arma `datos/agencias.json` con las agencias de Shalom: mira [docs/agencias.md](docs/agencias.md).

### 2. Tus pedidos en CSV

Exporta tu hoja de pedidos (Google Sheets, Excel o tu tienda) con estas columnas. Se aceptan con o sin tildes, en mayúsculas o minúsculas, separadas por `,` o `;`:

| Columna | Ejemplo | Nota |
|---|---|---|
| `codigo` | A1B2 | Tu código de pedido (obligatorio) |
| `documento` | 45678912 | DNI, CE o RUC del destinatario |
| `tipo_documento` | DNI | DNI por defecto |
| `nombre` | Rosa Quispe | Obligatorio con CE o RUC |
| `celular` | 987654321 | Acepta +51 y espacios |
| `agencia_id` | EJ-001 | Id del catálogo |
| `agencia` | shalom cerro colorado | Lo que escribió el cliente, para sugerir la agencia |
| `paquete` | PAQUETE S | SOBRE, PAQUETE XXS, XS, S, M, L |
| `clave` | 9812 | 4 dígitos, no consecutivos |
| `total` | 89.90 | Acepta `89,90` |
| `adelanto` | 30 | Si es menor que el total, el resto queda como saldo |
| `detalle` | polo negro M x2 | Sirve para detectar duplicados |

Mira `datos/pedidos.ejemplo.csv`.

### 3. Comandos

```bash
node dist/cli.js validar datos/pedidos.ejemplo.csv --agencias datos/agencias.ejemplo.json
node dist/cli.js agencia shalom zamacola --agencias datos/agencias.ejemplo.json
node dist/cli.js agencia --cerca -16.39,-71.54 --agencias datos/agencias.ejemplo.json
node dist/cli.js lote pedidos.csv --plantilla Formato-Pro-Masivo.xlsx --agencias datos/agencias.json --origen "AREQUIPA ZAMACOLA"
node dist/cli.js mensaje datos/pedidos.ejemplo.csv A1B2 en_destino
node dist/cli.js conciliar datos/pedidos.ejemplo.csv datos/movimientos.ejemplo.csv
node dist/cli.js clave 45679872
```

`lote` necesita la **plantilla oficial**: descárgala en tu Shalom Pro, en Registro masivo. El kit la llena reconociendo los encabezados y borra la fila de ejemplo que trae (si la subes tal cual, Shalom crea un envío de verdad). El kit **no sube nada**: subes tú cada archivo y revisas el precio en la pantalla de revisión antes de "Registrar envíos".

### Rastreo (opcional)

```bash
npm i playwright && npx playwright install chromium
node dist/cli.js rastrear 104167642 9DPK
```

Lee la página pública de rastreo como lo harías tú. Si Shalom pide login o captcha, responde `bloqueado` y no hace nada más. Úsalo cuando alguien pregunta por su pedido, no para barrer cientos de guías.

## En Cloudflare (API + panel)

```bash
npx wrangler d1 create shalom-kit          # copia el database_id en src/worker/wrangler.toml
npm run db:migrar -- --remote
npx wrangler secret put API_TOKEN --config src/worker/wrangler.toml
npm run worker:deploy
```

- `GET /`: panel con lo que hay que hacer hoy y los pedidos, con un botón de WhatsApp por pedido.
- `/api/*`: pide `Authorization: Bearer <API_TOKEN>`.
- Un cron diario (8:00 de Lima) calcula las alertas. Si pones `WEBHOOK_ALERTAS`, te las manda ahí (por ejemplo a n8n).

| Método | Ruta | Qué hace |
|---|---|---|
| POST | `/api/importar` | Sube tu CSV de pedidos (no sobrescribe los existentes) |
| GET | `/api/pedidos?estado=` | Lista pedidos |
| POST | `/api/pedidos` | Crea o actualiza pedidos en JSON |
| GET | `/api/pedidos/:codigo` | Un pedido y sus problemas |
| POST | `/api/pedidos/:codigo/guia` | Registra número y código de la guía |
| POST | `/api/pedidos/:codigo/estado` | Cambia el estado (`en_transito`, `en_destino`, `entregado`, `retorno`...) |
| POST | `/api/pedidos/:codigo/pago` | Registra un pago |
| GET | `/api/pedidos/:codigo/mensaje` | Texto y enlace de WhatsApp para el estado actual |
| POST | `/api/pedidos/:codigo/avisado` | Marca que ya avisaste la llegada |
| GET | `/api/alertas` | Qué hacer hoy |
| GET | `/api/lote` | Cómo se partiría la carga masiva |
| PUT | `/api/agencias` | Carga el catálogo de agencias |
| GET | `/api/agencias?q=` o `?lat=&lng=` | Busca agencias |
| POST | `/api/conciliar` | Cruza movimientos con saldos |

## Cambiarlo con tu IA

El proyecto está pensado para que Claude, Codex o cualquier agente lo modifique sin romperlo. Las reglas están en [AGENTS.md](AGENTS.md). Ejemplos de pedidos que funcionan bien:

- "Cambia el mensaje de llegada para que diga el horario de la agencia."
- "Shalom cambió el encabezado CLAVE por CLAVE DE RECOJO; ajusta la plantilla."
- "Agrega un comando que exporte los pedidos en tránsito a CSV."
- "Cambia el almacén gratis a 72 horas."

## Estructura

```
src/core/          reglas y lógica pura (sin red): validar, agencias, lotes, plazos, mensajes, cobros, csv
src/conectores/    cómo preguntarle a Shalom por un envío (manual, rastreo público)
src/plantilla/     rellenar la plantilla oficial de carga masiva
src/worker/        API, panel y cron en Cloudflare Workers + D1
src/cli.ts         comandos de terminal
tests/             pruebas (vitest)
datos/             ejemplos
docs/              agencias y límites
```

## Licencia

MIT. El conector de rastreo público está adaptado de [skills-finangher](https://github.com/lucasBecrod/skills-finangher) (MIT, © 2026 Finangher); ver [NOTICE](NOTICE).
