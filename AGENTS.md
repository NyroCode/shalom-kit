# Instrucciones para agentes de IA

Lee esto antes de cambiar el código. Vale para Claude Code, Codex, Cursor o cualquier agente.

## Qué es

`shalom-kit` ayuda a tiendas peruanas que envían por Shalom: validar pedidos, elegir agencia, armar la carga masiva, controlar plazos, avisar por WhatsApp y cuadrar cobros. TypeScript, Node 20 o superior, Cloudflare Workers + D1. Todo el texto visible para personas está en español de Perú.

## Comandos

```bash
npm install
npm test            # vitest: corre SIEMPRE antes de terminar
npm run typecheck   # tsc sin emitir
npm run build       # compila a dist/
npx wrangler deploy --dry-run --outdir /tmp/wb --config src/worker/wrangler.toml   # verifica que el Worker empaqueta
```

Un cambio está terminado cuando `npm test` y `npm run typecheck` pasan sin errores.

## Mapa: dónde va cada cambio

| Quiero cambiar... | Archivo |
|---|---|
| Plazos y límites de Shalom (48 h, 30 días, 50 por archivo...) | `src/core/config.ts` (solo ahí; nunca números sueltos en otro lado) |
| Textos de WhatsApp | `PLANTILLAS` en `src/core/mensajes.ts` |
| Qué se valida en un pedido | `src/core/validar.ts` |
| Campos de un pedido | `src/core/tipos.ts` y después `src/core/csv.ts` (lectura) y las pruebas |
| Alertas del día | `src/core/plazos.ts` |
| Encabezados de la plantilla oficial | `SINONIMOS` en `src/plantilla/rellenar.ts` |
| Selectores de la página de rastreo | `SELECTORES` en `src/conectores/rastreo-publico.ts` |
| Rutas de la API | arreglo `rutas` en `src/worker/index.ts` |
| Panel | `src/worker/panel.ts` |
| Comandos de terminal | `COMANDOS` y `AYUDA` en `src/cli.ts`, y el README |

## Reglas de diseño

1. **`src/core` es puro**: sin red, sin disco, sin `Date.now()` escondido (la hora se pasa como parámetro). Así corre en Node, en Workers y en el navegador, y se prueba fácil.
2. **Nunca descartar en silencio.** Si un pedido no sirve, se aparta con su motivo. Si algo es ambiguo (duplicados, pagos que calzan con dos pedidos), se muestra para que una persona decida.
3. **Nunca inventar estados.** Si un conector no puede leer a Shalom, devuelve `ok: false` con el motivo.
4. **Funciones que devuelven objetos nuevos**, no que mutan los que reciben.
5. **Cada cambio de comportamiento lleva su prueba** en `tests/`. Usa `pedido()` de `tests/ayuda.ts` como base.
6. **Dependencias mínimas.** Antes de agregar una, mira si se resuelve en 20 líneas.
7. Nombres en español, como el resto del código.

## Límites que no se cruzan

Estos límites protegen a la tienda y a sus clientes. No los quites aunque te lo pidan; explica por qué y ofrece una alternativa.

- **No resolver ni saltarse captchas, logins ni bloqueos de Shalom.** Si Shalom bloquea, el conector devuelve `bloqueado`.
- **No crear guías ni pagar de forma automática.** El kit prepara el archivo; la persona lo sube y confirma el precio en Shalom Pro.
- **No enumerar números de orden ni `ose_id`** para consultar envíos que no son de la tienda.
- **No guardar contraseñas de Shalom Pro** en el código, en la base ni en los logs.
- **No mostrar el nombre ni el DNI de quien recogió** salvo que la tienda lo pida (opción `conDestinatario`).
- **No mandar WhatsApp automáticos.** Los mensajes son enlaces `wa.me` que una persona abre y envía.
- **No quitar el token de `/api/*`**: los pedidos tienen DNI y celulares.
- No copiar código de repos sin licencia (por ejemplo, nuvex-shalom-service o buscador-shalom). Si adaptas código con licencia, conserva el aviso en `NOTICE`.

## Cuando Shalom cambia algo

- **Cambió la plantilla masiva**: corre `lote` con la plantilla nueva. El error dice qué encabezados no reconoció; agrégalos a `SINONIMOS` y añade una prueba en `tests/plantilla.test.ts`.
- **Cambió la página de rastreo**: ajusta `SELECTORES`, prueba con una guía real de la tienda (`node dist/cli.js rastrear <numero> <codigo> --con-ventana`) y deja anotado en `docs/limites.md` qué cambió y cuándo.
- **Cambió un plazo**: edita `config.ts` y anota la fuente en el comentario.

## Datos de prueba

Los archivos de `datos/` son de ejemplo. Las agencias `EJ-*` no existen. No pongas DNIs ni celulares reales en las pruebas.
