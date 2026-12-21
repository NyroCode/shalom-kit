# Usar shalom-kit con tu IA (Claude o ChatGPT)

shalom-kit funciona solo, en el navegador. Si además quieres pedirle cosas a tu IA
("revisa mis pedidos de hoy", "¿a quién le falta pagar?", "arma el WhatsApp del pedido A1B2"),
conéctala a **tu propia copia** de la API en Cloudflare.

Necesitas:

1. Tu copia desplegada (mira `crates/shalom-worker/README.md`). Te da una dirección,
   por ejemplo `https://shalom.tudominio.com`.
2. Tu `API_TOKEN` (la clave que pusiste con `wrangler secret put API_TOKEN`).
   Es como la llave de tu tienda: no la compartas ni la pegues en chats públicos.

## Claude (Claude Code)

shalom-kit trae un servidor MCP en `/api/mcp`. En una terminal:

```bash
claude mcp add --transport http shalom-kit https://shalom.tudominio.com/api/mcp \
  --header "Authorization: Bearer TU_API_TOKEN"
```

Después pídele, por ejemplo: "Con shalom-kit, revisa mis pedidos y dime qué falta".

Cualquier otro programa que hable MCP por HTTP sirve igual: misma dirección y la
cabecera `Authorization: Bearer TU_API_TOKEN`.

## ChatGPT (GPT personalizado)

1. En ChatGPT crea un GPT y entra a **Configurar → Acciones → Crear acción**.
2. Pega el contenido de `docs/openapi.yaml` y cambia la dirección de `servers`
   por la tuya.
3. En **Autenticación** elige **Clave de API**, tipo **Bearer**, y pega tu `API_TOKEN`.
4. Guarda y prueba: "¿Qué tengo que hacer hoy con mis envíos?".

## Qué puede hacer la IA

| Herramienta (MCP) | Qué hace |
|---|---|
| `revisar_pedidos` | Dice qué le falta a cada pedido y cuántos están listos. |
| `ver_pedido` | Un pedido con su saldo por cobrar. |
| `agregar_pedidos` | Agrega pedidos desde texto CSV. No sobrescribe. |
| `pendientes_de_hoy` | Dejar paquetes, avisar llegadas, cobrar saldos, recoger a tiempo. |
| `mensaje_whatsapp` | Texto y enlace de WhatsApp. **No lo envía.** Con saldo, nunca pasa la clave. |
| `buscar_agencia` | La agencia por lo que escribió el cliente. |
| `cambiar_estado` | Anota en qué va el envío. |
| `anotar_pago` | Anota un yapeo o pago ya recibido. |
| `agencias_en_lugar` | Agencias que reciben envíos en un departamento, provincia o distrito. |
| `cotizar` | Precio de referencia según tu tabla de tarifas (no es el precio de Shalom). |
| `consultar_dni` | Nombre por DNI con el servicio y token que configuraste. |
| `rotulo` | Dirección del rótulo en PDF de un pedido (sin la clave). |
| `agente_conectado` | Si el agente de la PC de la tienda está conectado y si tiene abierta la sesión de Shalom Pro. |
| `rastrear_guia` | Rastrea una guía en la página de Shalom y, si es de un pedido, anota el estado. Necesita el agente. |
| `cotizar_shalom` | Precio real de Shalom entre dos lugares. Necesita el agente. |
| `shalom_pro` | Pendientes, historial, comprobantes, rótulo oficial, cambiar clave o subir un lote en Shalom Pro. Necesita el agente con `--pro`. **Solo registra envíos (cuesta dinero) si el agente se inició con `--permitir-registrar`**; si no, los deja en la revisión de Shalom Pro. |

Las cuatro últimas trabajan con **el agente**: `shalom-kit agente` abierto en la PC de la
tienda, con Chrome (mira `docs/agente.md`). Si no está abierto, la IA te lo dice.

La IA no escribe la contraseña de Shalom Pro (la escribe una persona en la ventana del
agente) y no paga nada. Solo registra envíos si tú iniciaste el agente con `--permitir-registrar`.

## Para quien programa

Agregar una herramienta: `crates/shalom-worker/src/mcp.rs` (lista en `herramientas()`,
lógica en `llamar()`) y una prueba en `e2e/prueba-api.sh`.
