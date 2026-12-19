# Investigación: herramientas para Shalom y problemas de quienes envían

19/12/2026. Cada afirmación lleva su fuente. Lo que no se pudo comprobar está en la sección 7.

## 1. El TikTok

`https://vt.tiktok.com/ZSGVN1p7X/` redirige a `tiktok.com/@ecommercepe/video/7716415428905618695`. **No se pudo ver**: TikTok bloquea la lectura automática y el video no aparece en buscadores. Lo que sigue describe el mercado de herramientas para Shalom, no ese video en particular.

## 2. Qué se vende alrededor de Shalom

| Producto | Qué ofrece | Precio publicado |
|---|---|---|
| Mathyu's APIs (shalom.mathyusolutions.com) | API de rastreo y rastreo en lote, agencias, cotización, crear guías con la cuenta Shalom Pro del cliente, rótulos, webhooks, MCP | Prueba gratis (20 consultas al mes), S/ 25, S/ 49 y S/ 399 al mes |
| Shalom API Perú (shalom-api.lat, shalom-api-peru.com) | Rastreo, agencias, guías individuales y masivas, webhooks, nodo n8n | No publica; la key se pide por WhatsApp |
| yavendió! | Bot de WhatsApp: elige agencia, guías en lote, 3 avisos de seguimiento, entrega la clave | No publica; requiere plan Pro |
| Ruta Directa | Agenda de envíos por WhatsApp y buscador de agencias | S/ 1,63 o S/ 3,30 por día |
| Finangher | Sistema de ventas con skills MIT para rastrear y despachar | S/ 19.90 al mes por local |
| DEVAEMY, Flujos Inteligentes | Guías desde el pedido, avisos por WhatsApp, CRM | No publican |

No hay plugins de WooCommerce o Shopify que integren Shalom, ni cursos de pago específicos. Todos los servicios que crean guías entran con el usuario y la contraseña de Shalom Pro del cliente.

## 3. API oficial y términos

- **No hay API oficial.** Lo oficial es Shalom Pro, con carga masiva por Excel (máximo 50 envíos por archivo y 10 por destinatario).
- **Términos (08/08/2022):** no prohíben de forma expresa el scraping. La cláusula 5 deja al cliente responsable si un tercero usa su cuenta. El `robots.txt` de shalom.com.pe permite todo.
- **Barreras técnicas crecientes:** API abierta en 2024-25; después tokens HMAC y respuestas cifradas AES; reCAPTCHA en el rastreo desde junio de 2026; según Mathyu, login para rastrear desde el 30/11/2026 (no verificado). Shalom Pro tiene WAF y reCAPTCHA.

## 4. Repos que ya existen

| Repo | Qué hace | Lenguaje | Licencia | Último cambio | ¿Funciona hoy? |
|---|---|---|---|---|---|
| lucasBecrod/skills-finangher | Skills para Claude: rastreo con Playwright sobre la página pública, despacho en tanda | JavaScript | MIT | 17/12/2026 | Funcionaba el 16/11/2026 según el repo; no probado aquí (la red de esta sesión bloquea Shalom) |
| Mathyu-s-Solutions/shalom-api | SDK cliente de la API de pago de Mathyu (no hace scraping) | TypeScript | MIT | 07/12/2026 | Depende del servicio de pago |
| srsergiolazaro/mcp-shalom | Servidor MCP sobre la API antigua | TypeScript | MIT | 08/05/2025 | Probablemente no: usa el dominio y las rutas viejas |
| Crsto22/nuvex-shalom-service | Microservicio NestJS que crea guías en Shalom Pro con Playwright | TypeScript | Sin licencia | 21/11/2026 | Según su autor sí; no se puede reutilizar su código |
| eliastg28/buscador-shalom | Sugiere la agencia más cercana desde una hoja de pedidos | HTML/JS | Sin licencia | 07/12/2026 | Sí (datos estáticos); no se puede reutilizar |
| TJhon/PKG_tracker_peru | Rastreo sobre la API antigua | Python | GPL-3.0 | 17/09/2024 | No: API vieja |
| adrianohuaman05-max/shalom-avisos | Avisos por Telegram con Playwright en GitHub Actions | Python | Sin licencia | — | Según su autor, con fallas de login |

Ninguno resuelve el ciclo completo de la tienda. Los que crean guías dependen de navegadores automatizados contra Shalom Pro, y se rompen con cada cambio.

## 5. Los problemas más comunes (con fuente)

1. **Rastrear guía por guía, sin avisos automáticos.** 9 fuentes. Ej.: https://yavendio.com/us/integrations/shalom ("Shalom no publica documentación para desarrolladores"), https://github.com/Crsto22/nuvex-shalom-service.
2. **Crear guías una por una y volver a escribir los datos.** 8 fuentes. Asistente de 9 pasos en Shalom Pro; una tienda tuvo que cotejar 1.555 guías por DNI o celular: https://github.com/frankzk/kapso-sales-dashboard/pull/921.
3. **Avisar al cliente y pasarle la clave de recojo.** 7 fuentes. Si el cliente no se entera, empieza a correr el almacén: https://productowinner.com/blog/pago-contra-entrega-shalom.
4. **Clientes que no recogen: almacén, abandono y retornos caros.** 6 fuentes. 48 h gratis, abandono a los 30 días, flete de ida y vuelta. Shalom cierra retornos como "entregado": en una tienda, 48 "recogidos" en 75 días eran retornos tras 15 a 41 días en agencia: https://github.com/frankzk/kapso-sales-dashboard/pull/820.
5. **Contraentrega y cobro.** 6 fuentes. Comisiones y plazos del Cobro Seguro no publicados; las tiendas piden adelanto y cobran el saldo por Yape y lo cuadran a mano: https://kom.pe/olva-courier-shalom-envios-tienda-online-lima/.

Siguen: paquetes perdidos o abiertos (Indecopi, prensa), reclamos sin respuesta, retrasos, agencia equivocada, errores en datos del destinatario, cotizar, llevar el paquete a la agencia y fallas de la app.

## 6. Qué decidimos construir

- **Base:** código propio con licencia MIT, en Rust (rápido, compila a WebAssembly para el navegador y para Cloudflare Workers). Ningún repo existente servía de base completa: los útiles sin licencia no se pueden copiar, y los MIT son un SDK de un servicio de pago o un MCP desfasado. Solo la forma de leer el rastreo público viene de Finangher (MIT), con su aviso en `NOTICE`.
- **Enfoque:** lo que más tiempo quita y **no necesita** la API cerrada. Validar, elegir agencia, rellenar la plantilla oficial, controlar plazos y retornos, avisar por WhatsApp y cuadrar cobros.
- **Conectores intercambiables:** si Shalom rompe el rastreo, el resto sigue funcionando con el conector manual.
- **Autoalojado en Cloudflare:** la contraseña de Shalom Pro nunca sale del negocio (de hecho, el kit no la pide).
- **Sin captchas, sin crear guías solo, sin WhatsApp automático:** por los términos de Shalom, por la Ley 29733 y para no depender de algo que Shalom bloquea.

## 7. Lo que no se pudo verificar

- El contenido del TikTok.
- Si el rastreo público pide login hoy al buscar (la página carga sin pedirlo, pero no se envió el formulario).
- Los 13 encabezados exactos de la plantilla oficial: el kit los reconoce por sinónimos y avisa si falta alguno.
- Reseñas de Google Maps, Reclamos.pe e Indecopi "Mira a quién le compras".
- Los plazos (48 h, 30 días) en la web oficial: vienen de terceros que citan los términos.
