# El agente: Chrome en la PC de la tienda, conectado a la API y a Claude

Algunas cosas solo se pueden hacer con un navegador real: rastrear en la página pública
de Shalom, ver la tarifa real, leer el catálogo oficial de agencias y todo lo de
Shalom Pro. Un Worker de Cloudflare no puede abrir Chrome, así que esas tareas las hace
**el agente**: el mismo programa `shalom-kit` corriendo en la computadora de la tienda.

```
API / Claude  ──►  cola de trabajos (D1)  ◄──  shalom-kit agente (PC de la tienda, Chrome)
```

1. La API o Claude piden algo (por ejemplo, rastrear una guía). Se crea un *trabajo*.
2. El agente pregunta cada 2 segundos si hay trabajo, lo hace con Chrome y devuelve el resultado.
3. La API espera hasta 25 segundos la respuesta. Si tarda más, devuelve el id del trabajo
   para consultarlo después.

## Shalom Pro sin guardar la contraseña

`shalom-kit agente --pro` abre una ventana de Chrome en `pro.shalom.pe`. **Una persona de la
tienda escribe su correo y su contraseña ahí, a mano**. shalom-kit nunca toca esos campos,
no los lee y no guarda la contraseña. Solo reutiliza la sesión abierta en esa ventana
(el perfil de Chrome vive en la carpeta de la tienda, `~/.shalom-kit/perfil-pro`).

Si Shalom cierra la sesión (por ejemplo, porque alguien entró desde otra computadora:
Shalom Pro admite una sola sesión a la vez), los trabajos de Shalom Pro responden
`sin_sesion` y el agente vuelve a mostrar la pantalla de ingreso.

Registrar envíos **cuesta dinero**. Por eso el agente solo pulsa «Registrar envíos» si se
inició con `--permitir-registrar` y el trabajo lo pide (`registrar: true`). Si falta una de
las dos cosas, sube el archivo, deja los envíos en la revisión de Shalom Pro con su precio
y una persona los confirma en la ventana.

## Protocolo

Todo va con `Authorization: Bearer <API_TOKEN>`.

### Para el agente

- `GET /api/agente/trabajo?version=0.3.0&pro=1&registrar=0`
  Toma el trabajo pendiente más antiguo y lo marca como tomado. Responde
  `{"id","tipo","datos"}` o `204` si no hay nada. También anota que el agente está conectado
  (`pro=1` si la sesión de Shalom Pro está abierta; `registrar=1` si se inició con
  `--permitir-registrar`).
- `POST /api/agente/trabajo/{id}` con `{"ok":true,"resultado":{...}}` o
  `{"ok":false,"error":"texto para la tienda","codigo":"sin_sesion|bloqueado|no_permitido|sin_respuesta|uso"}`.

### Para la tienda, la API y Claude

- `GET /api/agente` → `{"conectado":bool,"visto_en","version","pro":bool,"registrar":bool,"pendientes":n}`.
  Conectado = el agente preguntó en los últimos 90 segundos.
- `POST /api/trabajos` con `{"tipo","datos","esperar":25}` → `{"id","estado","resultado"?,"error"?,"codigo"?}`.
  `estado` es `pendiente`, `tomado`, `listo` o `error`. `esperar` va de 0 a 25 segundos.
- `GET /api/trabajos/{id}` → lo mismo.
- Atajos: `POST /api/rastrear` (`{"numero","codigo"}`) y
  `GET /api/cotizar/shalom?origen=&destino=&aereo=1`.

Un trabajo pendiente que nadie toma en 15 minutos pasa a `error` («no hay agente
conectado»). Uno tomado que no vuelve en 10 minutos también.

## Tipos de trabajo

| tipo | datos | resultado |
|---|---|---|
| `rastrear` | `numero`, `codigo` | el resultado de rastreo (`ok`, `estado`, `estado_shalom`, `desde`, `aviso`, `error`, `mensaje`, `consultado_en`) |
| `rastrear_lote` | `guias`: hasta 50 `{numero,codigo}` | `{"guias":[{"numero","codigo","resultado"}]}` |
| `cotizar_shalom` | `origen`, `destino`, `aereo` (opcional) | `{"origen","destino","origen_elegido","destino_elegido","servicio","tiempo","precios":[{"paquete","precio","precio_kilo","precio_volumen","medidas"}],"consultado_en"}` |
| `agencias_oficiales` | `guardar` (opcional: reemplaza el catálogo) | `{"agencias":[Agencia],"total","consultado_en"}` |
| `pro_pendientes` | — | `{"filas":[{"orden","codigo","texto"}]}` |
| `pro_historial` | — | `{"filas":[{"texto","columnas":[...]}]}` |
| `pro_comprobantes` | — | `{"documentos":[{"texto","enlace"}]}` |
| `pro_rotulo` | `orden` | `{"orden","pdf_base64"}` |
| `pro_subir_lote` | `codigos`: hasta 50 códigos de pedido, `registrar` (opcional) | `{"envios":[{"texto","documento","precio"}],"total","registrado":bool,"ordenes":[{"orden","codigo","documento"}]}` |
| `pro_cambiar_clave` | `orden`, `clave` | `{"orden","ok":true}` |

Qué hace la API con los resultados:

- `rastrear` y `rastrear_lote`: si la guía es de un pedido, le pone el estado nuevo cuando es
  un cambio posible (mismas reglas que `cambiar_estado`) y eso dispara el webhook.
- `agencias_oficiales` con `guardar: true`: reemplaza el catálogo de agencias.
- `pro_subir_lote` con `registrado: true`: le pone a cada pedido su N° de orden y código
  (se cruzan por documento) y eso dispara el webhook.

## Vigilancia

`shalom-kit agente --vigilar-cada 30` rastrea cada 30 minutos los pedidos con guía que aún
no se entregaron y anota los cambios en la API. Así el webhook avisa solo cuando Shalom
mueve un envío, sin que nadie lo pida.

## Lo que el agente no hace

- No escribe ni guarda la contraseña de Shalom Pro.
- No resuelve captchas: si Shalom pide uno, el trabajo responde `bloqueado`.
- No usa la API interna cifrada de Shalom: opera las páginas como una persona.
