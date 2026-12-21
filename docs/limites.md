# Límites y riesgos

Lo que conviene saber antes de automatizar algo con Shalom. No es asesoría legal.

## Shalom no tiene API pública

No hay documentación oficial para desarrolladores. Lo oficial para empresas es **Shalom Pro** (pro.shalom.pe), con registro individual y carga masiva por Excel. Todos los servicios que venden "API de Shalom" son de terceros y no están afiliados.

## Qué dicen los términos (versión del 08/08/2022)

En https://shalom.com.pe/faq/tyc:

- No hay una cláusula que prohíba de forma expresa el uso automatizado.
- Cláusula 5: el cliente "asume la responsabilidad del manejo por terceros de las plataformas virtuales". Si das tu contraseña de Shalom Pro a un servicio externo, el riesgo es tuyo. Por eso este kit no guarda contraseñas.
- Cláusula 8: el remitente es responsable de la confidencialidad de la clave de seguridad.
- `robots.txt` de shalom.com.pe permite todo (revisado el 19/12/2026).

## Shalom sí pone barreras técnicas

- 2024-2025: API interna abierta.
- Después: tokens firmados y respuestas cifradas.
- Junio de 2026: reCAPTCHA en la búsqueda de rastreo.
- Noviembre de 2026: según un proveedor, Shalom empezó a pedir login para rastrear (no verificado).
- Shalom Pro tiene WAF y reCAPTCHA.

Que no esté prohibido por escrito no significa que Shalom lo quiera. Por eso el kit:

- Nunca resuelve ni salta captchas ni logins.
- Nunca usa endpoints internos ni claves sacadas del JavaScript de Shalom.
- Nunca guarda la contraseña de Shalom Pro: una persona entra a mano en la ventana del agente.
- Solo registra envíos en Shalom Pro si la tienda inicia el agente con `--permitir-registrar` y lo pide. Nunca paga.
- Nunca enumera números de orden para ver envíos ajenos.
- Usa el rastreo público para los pedidos de la propia tienda (a pedido o con `--vigilar-cada`), nunca para barrer guías ajenas.

## Datos personales (Ley 29733)

Los pedidos tienen DNI, nombres y celulares. La página de rastreo de Shalom muestra el nombre y el DNI de quien recogió: el kit no los devuelve salvo que se pida. Protege el Worker con un `API_TOKEN` largo y no compartas el panel.

## Plazos

Los plazos de `crates/shalom-core/src/config.rs` (48 h de almacén gratis, abandono a los 30 días, 24 h para dejar el paquete, 50 envíos por archivo) salen de terceros que citan los términos de Shalom y de pruebas publicadas en GitHub. Confírmalos con Shalom antes de prometérselos a un cliente.

## Registro de cambios de Shalom

| Fecha | Qué cambió | Efecto en el kit |
|---|---|---|
| 19/12/2026 | Primera versión del kit | Rastreo público sin probar contra una guía real (ver investigacion.md) |
| 19/12/2026 | Versión 0.2 en Rust | Rastreo probado con Chrome real contra una página con la misma forma que la de Shalom, no contra Shalom |
| 21/12/2026 | Versión 0.3: agente, tarifa real, agencias oficiales y Shalom Pro con sesión manual | Tarifa real y agencias probadas en la página real de Shalom a mano; scripts de Shalom Pro escritos con lo publicado por otros proyectos y probados contra una copia, falta una prueba con una cuenta real |
