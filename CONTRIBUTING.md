# Cómo contribuir

¡Gracias por ayudar! shalom-kit lo mantiene la comunidad de tiendas y desarrolladores que envían por Shalom.

## Antes de empezar

1. Lee [AGENTS.md](AGENTS.md): explica dónde va cada cambio y los límites que no se cruzan.
2. Instala Rust (https://rustup.rs) y el destino web: `rustup target add wasm32-unknown-unknown`.
3. Para la web: `cargo install wasm-bindgen-cli --version 0.2.130`.

## Flujo

1. Abre un issue contando el problema real (qué pasa en tu tienda, qué esperabas).
2. Haz tu cambio con su prueba al lado del código.
3. Corre `./scripts/probar-todo.sh`.
4. Abre un pull request con un "Antes" y un "Después" en palabras simples.

## Lo que más ayuda

- **Shalom cambió algo** (formato masivo, página de rastreo, plazos): avisa con la fecha y, si puedes, la corrección.
- **Catálogo de agencias**: comparte cómo armaste el tuyo (sin datos de clientes).
- **Integraciones** con tiendas (WooCommerce, Shopify, Google Sheets) que exporten la hoja de pedidos.

## Reglas

- Nada de datos reales de personas (DNI, celulares, nombres) en pruebas, ejemplos o issues.
- Nada que salte captchas o logins de Shalom, ni que use su API interna cifrada. Esos PR se cierran.
- Textos en español claro, para alguien que no programa.
