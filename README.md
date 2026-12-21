# shalom-kit

Herramienta libre (MIT) para tiendas que envían por **Shalom** en Perú. Hace en minutos lo que hoy se hace a mano o se paga cada mes:

- **Revisa tus pedidos** antes de llegar a Shalom: DNI, RUC (con dígito verificador), celular, agencia y clave de recojo. Shalom rechaza claves consecutivas como `1234`.
- **Elige la agencia correcta** por lo que escribió el cliente ("shalom de zamácola") o por cercanía.
- **Arma la carga masiva**: llena el formato oficial de Shalom Pro, de 50 en 50 y con máximo 10 envíos por destinatario. Separa lo incompleto y señala pedidos repetidos.
- **Controla los plazos**: guía sin dejar en agencia, aviso de llegada, horas de almacén gratis, riesgo de abandono y "entregados" que en realidad son retornos.
- **Avisa por WhatsApp** con un enlace listo: lo abres y tocas Enviar. Si falta el saldo, el mensaje lo cobra antes de pasar la clave.
- **Cuadra cobros**: cruza tus yapeos o transferencias con los saldos. Lo dudoso no lo adivina: te lo muestra.
- **Rastrea** en la página pública de Shalom con un Chrome real, sin login y sin resolver captchas.

Escrito en **Rust**: el mismo núcleo corre en el navegador (WebAssembly), en la terminal y en Cloudflare Workers.

> **No es oficial.** Shalom Empresarial S.A.C. no tiene API pública y este proyecto no está afiliado a Shalom. Lee [docs/limites.md](docs/limites.md).

## Por qué existe

Hay servicios que cobran de S/ 19.90 a S/ 399 al mes por rastrear guías o mandar avisos, y casi todos piden la contraseña de tu Shalom Pro. Según los términos de Shalom, si un tercero usa tu cuenta, el riesgo es tuyo. Aquí **tus datos no salen de tu equipo**: el asistente web procesa todo en el navegador. Y lo que más tiempo quita (revisar, elegir agencia, armar el Excel, avisar, controlar plazos, cuadrar cobros) no necesita la API cerrada de Shalom.

La investigación está en [docs/investigacion.md](docs/investigacion.md).

## Usarlo

### En el navegador (lo más fácil)

Abre la página del asistente y sigue los 5 pasos:

1. **Agencias:** carga tu lista de agencias (o prueba con la de ejemplo).
2. **Pedidos:** sube tu Excel o CSV de pedidos. Corrige lo que marque en rojo.
3. **Archivo para Shalom:** sube el formato oficial que descargas en Shalom Pro (Registro masivo) y descarga los archivos llenos. Súbelos en Shalom Pro, revisa el precio y recién ahí pulsa *Registrar envíos*.
4. **Seguimiento:** anota el número de orden y el código de cada ticket, cambia el estado y avisa por WhatsApp.
5. **Cobros:** sube tus movimientos de Yape, Plin o el banco.

Todo queda guardado en tu navegador. Usa *Guardar copia de mis datos* para pasarlo a otro equipo.

Para correrlo en tu computadora:

```bash
./scripts/construir-web.sh
cd web && python3 -m http.server 8000   # abre http://localhost:8000
```

### En la terminal

```bash
cargo install --path crates/shalom-cli
shalom-kit --agencias datos/agencias.ejemplo.json validar datos/pedidos.ejemplo.csv
shalom-kit --agencias datos/agencias.json lote pedidos.xlsx --plantilla Formato-Pro-Masivo.xlsx --origen "AREQUIPA ZAMACOLA"
shalom-kit --agencias datos/agencias.ejemplo.json agencia shalom zamacola
shalom-kit --agencias datos/agencias.ejemplo.json agencia --cerca -16.39,-71.54
shalom-kit --agencias datos/agencias.ejemplo.json mensaje datos/pedidos.ejemplo.csv A1B2 en_destino
shalom-kit conciliar datos/pedidos.ejemplo.csv datos/movimientos.ejemplo.csv
shalom-kit alertas shalom-kit-copia.json          # la copia que guardas desde el asistente web
shalom-kit rastrear 104167642 9DPK                 # necesita Chrome o Chromium (variable CHROME)
shalom-kit clave 45679872
shalom-kit cotizar-shalom Zamacola "Av Antonio Lorena"   # tarifa real, de la calculadora pública de Shalom
shalom-kit agencias-oficiales --salida datos/agencias.json   # catálogo oficial completo (25 departamentos)
```

### Shalom Pro sin dar tu contraseña

`shalom-kit pro` abre Chrome en Shalom Pro y **una persona de tu tienda entra con su correo y su contraseña, a mano**. shalom-kit no toca esos campos ni guarda la contraseña: solo usa la sesión que queda abierta (la guarda Chrome, como cuando marcas «Recuérdame»).

```bash
shalom-kit pro entrar                       # abre la ventana y espera a que entres
shalom-kit pro plantilla                    # baja la plantilla oficial de carga masiva
shalom-kit pro subir salida/carga-masiva-1.xlsx              # sube y muestra la revisión con precios
shalom-kit pro subir salida/carga-masiva-1.xlsx --registrar  # además pulsa «Registrar envíos» (cuesta)
shalom-kit pro pendientes                   # órdenes y códigos de los envíos pendientes
shalom-kit pro rotulo 104167642             # rótulo oficial en PDF
shalom-kit pro clave 104167642 9812         # cambia la clave de recojo
shalom-kit pro historial
shalom-kit pro comprobantes
```

### El agente: Chrome en tu PC, conectado a tu API y a Claude

Rastrear, la tarifa real, las agencias oficiales y Shalom Pro necesitan un navegador. Con el agente corriendo en la PC de la tienda, tu API y tu IA pueden pedirlos:

```bash
shalom-kit agente --api https://shalom.tudominio.com --token TU_TOKEN --pro --vigilar-cada 30
```

`--pro` abre la ventana de Shalom Pro para que alguien entre. `--vigilar-cada 30` rastrea cada 30 minutos los pedidos con guía y tu webhook avisa cuando Shalom los mueve. El agente solo registra envíos (lo que cuesta) si lo inicias con `--permitir-registrar`. Detalle en [docs/agente.md](docs/agente.md).

### En Cloudflare (tu propio dominio)

Sirve el asistente web y una API con base de datos D1, con revisión diaria de plazos. Pasos en [crates/shalom-worker/README.md](crates/shalom-worker/README.md).

### Más funciones de la API

Webhook firmado en cada cambio de estado, rótulo en PDF, agencias por departamento, provincia y distrito, tarifas de referencia, consulta de DNI con tu propio token y rastreo de hasta 50 guías. Con el agente, además: rastreo, tarifa real y Shalom Pro desde la API (`/api/rastrear`, `/api/cotizar/shalom`, `/api/trabajos`). Detalle en [crates/shalom-worker/README.md](crates/shalom-worker/README.md#funciones-extra).

### Con tu IA (Claude o ChatGPT)

Tu copia en Cloudflare trae un servidor MCP en `/api/mcp` y una descripción OpenAPI para un GPT personalizado. Le pides "revisa mis pedidos de hoy" o "arma el WhatsApp del pedido A1B2" y responde con tus datos. Pasos en [docs/ia.md](docs/ia.md).

## Tu hoja de pedidos

Columnas (con o sin tildes, mayúsculas o minúsculas, separadas por `,` o `;`, o en Excel):

| Columna | Ejemplo | Nota |
|---|---|---|
| `codigo` | A1B2 | Tu código de pedido (obligatorio) |
| `documento` | 45678912 | DNI, CE o RUC del destinatario |
| `tipo_documento` | DNI | DNI por defecto |
| `nombre` | Rosa Quispe | Obligatorio con CE o RUC |
| `celular` | 987654321 | Acepta +51 y espacios |
| `agencia` | shalom cerro colorado | Lo que escribió el cliente; si calza con una sola agencia, se elige sola |
| `agencia_id` | EJ-001 | Opcional: el id exacto de tu catálogo |
| `paquete` | PAQUETE S | SOBRE, PAQUETE XXS, XS, S, M o L |
| `clave` | 9812 | 4 dígitos, no consecutivos. Si falta, el kit sugiere una |
| `total` | 89.90 | Acepta `89,90` y `S/ 89,90` |
| `adelanto` | 30 | Si es menor que el total, el resto queda como saldo |
| `detalle` | polo negro M x2 | Sirve para detectar pedidos repetidos |

Si Excel borró el 0 inicial de un DNI (01234567 → 1234567), el kit lo completa y te avisa.

## Cambiarlo con tu IA

Está hecho para que Claude, Codex o cualquier agente lo modifique sin romperlo. Las reglas están en [AGENTS.md](AGENTS.md). Pedidos que funcionan bien:

- "Cambia el mensaje de llegada para que diga el horario de la agencia."
- "Shalom cambió el encabezado CLAVE por CLAVE DE RECOJO: ajusta la plantilla."
- "Cambia el almacén gratis a 72 horas."
- "Agrega un paso al asistente para imprimir rótulos."

## Estructura

```
crates/shalom-core/     reglas y lógica pura: validar, agencias, lotes, plazos, mensajes, cobros, csv
crates/shalom-excel/    leer Excel de pedidos y llenar el formato oficial de Shalom Pro
crates/shalom-web/      el núcleo compilado a WebAssembly para el asistente web
crates/shalom-cli/      la herramienta de terminal
crates/shalom-rastreo/  Chrome: rastreo, tarifa real, agencias oficiales y Shalom Pro (sesión manual)
crates/shalom-worker/   API y revisión diaria en Cloudflare Workers + D1
web/                    asistente web (HTML, CSS y JS sin frameworks)
e2e/                    pruebas de punta a punta (navegador y API)
datos/                  ejemplos (agencias y personas inventadas) y ubigeo del INEI
docs/                   investigación, agencias y límites
```

## Pruebas

```bash
./scripts/probar-todo.sh
```

Corre las pruebas de Rust, revisa el estilo, compila la web y, si hay Chromium, prueba el asistente en un navegador real. Ver [CONTRIBUTING.md](CONTRIBUTING.md).

## Licencia

MIT. La forma de leer el rastreo público viene de [skills-finangher](https://github.com/lucasBecrod/skills-finangher) (MIT, © 2026 Finangher); ver [NOTICE](NOTICE).
