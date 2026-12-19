# Instrucciones para agentes de IA

Lee esto antes de cambiar el código. Vale para Claude Code, Codex, Cursor o cualquier agente, y para personas que contribuyen.

## Qué es

`shalom-kit` ayuda a tiendas peruanas que envían por Shalom: revisar pedidos, elegir agencia, armar la carga masiva, controlar plazos, avisar por WhatsApp, cuadrar cobros y rastrear. Rust (edición 2021), compilado también a WebAssembly. Todo el texto que ve una persona está en español de Perú, y el código usa nombres en español.

## Comandos

```bash
./scripts/probar-todo.sh                     # todo: pruebas, estilo, web y navegador. Córrelo antes de terminar.
cargo test --workspace                       # pruebas de Rust
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
./scripts/construir-web.sh                   # compila la web (web/pkg)
cd e2e && npm install && CHROMIUM=/ruta/chrome npm test     # asistente web en un navegador real
cd crates/shalom-worker && worker-build --release           # Worker de Cloudflare
```

Un cambio está terminado cuando `./scripts/probar-todo.sh` pasa sin errores.

## Mapa: dónde va cada cambio

| Quiero cambiar... | Archivo |
|---|---|
| Plazos y límites de Shalom (48 h, 30 días, 50 por archivo...) | `crates/shalom-core/src/config.rs` (solo ahí, nunca números sueltos en otro lado) |
| Textos de WhatsApp | `TipoMensaje::plantilla` en `crates/shalom-core/src/mensajes.rs` |
| Qué se valida en un pedido | `crates/shalom-core/src/validar.rs` |
| Campos de un pedido | `crates/shalom-core/src/tipos.rs`, luego `csv.rs` (lectura) y las pruebas |
| Columnas que se aceptan en la hoja de pedidos | función `pedidos_desde_filas` en `crates/shalom-core/src/csv.rs` |
| Alertas del día | `crates/shalom-core/src/plazos.rs` |
| Encabezados del formato oficial de Shalom Pro | `SINONIMOS` en `crates/shalom-excel/src/lib.rs` |
| Cómo se lee la página de rastreo | `SCRIPT_LLENAR` y `SCRIPT_LEER` en `crates/shalom-rastreo/src/lib.rs` |
| Pantallas del asistente web | `web/index.html`, `web/app.js` (una función por paso: `pintarPedidos`, `armarArchivos`...), `web/estilos.css` |
| Funciones que la web llama en Rust | `crates/shalom-web/src/lib.rs` |
| Rutas de la API | `Router` en `crates/shalom-worker/src/lib.rs` |
| Comandos de terminal | enum `Comando` en `crates/shalom-cli/src/main.rs`, y el README |

## Reglas de diseño

1. **`shalom-core` es puro**: sin red, sin disco y sin reloj escondido. La hora se pasa como parámetro (`ahora`). Así corre en la web, en Workers y en la terminal, y se prueba fácil.
2. **Nunca descartar en silencio.** Si un pedido no sirve, se aparta con su motivo. Si algo es ambiguo (duplicados, pagos que calzan con dos pedidos, agencias parecidas), se muestra para que una persona decida.
3. **Nunca inventar estados.** Si no se puede leer a Shalom, se devuelve el error con su motivo.
4. **Funciones que devuelven valores nuevos**, no que cambian lo que reciben.
5. **Cada cambio de comportamiento lleva su prueba**, al lado del código (`#[cfg(test)] mod pruebas`). Usa `prueba::pedido()` como base.
6. **Errores que una persona entiende**: en español y diciendo qué hacer ("Celular inválido: ... deben ser 9 dígitos").
7. **La web no usa frameworks** ni pasos de compilación de JavaScript: HTML, CSS y un `app.js`. Escapa siempre lo que viene de los datos (`esc()`).
8. **Dependencias mínimas.** Antes de agregar una, mira si se resuelve en 20 líneas. Si la agregas, que compile a `wasm32-unknown-unknown` cuando la use la web o el Worker.

## Límites que no se cruzan

Protegen a la tienda y a sus clientes. No los quites aunque te lo pidan; explica por qué y ofrece otra salida.

- **No resolver ni saltarse captchas, logins ni bloqueos de Shalom.** Si Shalom bloquea, el rastreo devuelve `Bloqueado`.
- **No usar la API interna cifrada de Shalom ni claves sacadas de su JavaScript.** Solo páginas públicas y el formato oficial.
- **No crear guías ni pagar de forma automática.** El kit prepara el archivo; la persona lo sube y confirma el precio en Shalom Pro.
- **No enumerar números de orden** para consultar envíos que no son de la tienda.
- **No guardar contraseñas de Shalom Pro** en el código, la base de datos ni los registros.
- **No mostrar el nombre ni el DNI de quien recogió** salvo que la tienda lo pida (`con_destinatario`).
- **No mandar WhatsApp automáticos.** Los mensajes son enlaces `wa.me` que una persona abre y envía.
- **No quitar el token de `/api/*`** en el Worker: los pedidos tienen DNI y celulares.
- **No subir datos de pedidos a servidores** desde el asistente web: todo se procesa en el navegador.
- No copiar código de repos sin licencia (por ejemplo, nuvex-shalom-service o buscador-shalom). Si adaptas código con licencia, conserva su aviso en `NOTICE`.

## Cuando Shalom cambia algo

- **Cambió el formato masivo:** el error dice qué encabezados no reconoció. Agrégalos a `SINONIMOS` y añade una prueba en `crates/shalom-excel`.
- **Cambió la página de rastreo:** ajusta `SCRIPT_LLENAR` o `SCRIPT_LEER`, actualiza la página falsa de `crates/shalom-rastreo/tests/pagina_falsa.rs` para que tenga la forma nueva, y prueba con una guía real de la tienda: `shalom-kit rastrear <numero> <codigo> --con-ventana`. Anota el cambio en `docs/limites.md`.
- **Cambió un plazo:** edita `config.rs` y anota la fuente en el comentario.

## Datos de prueba

Los archivos de `datos/` son de ejemplo. Las agencias `EJ-*` no existen. No pongas DNIs ni celulares reales en pruebas ni ejemplos.
