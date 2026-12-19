# CLAUDE.md

Las instrucciones para agentes están en [AGENTS.md](AGENTS.md). Léelas completas antes de cambiar algo.

Resumen: `./scripts/probar-todo.sh` debe pasar; `crates/shalom-core` es puro (sin red, disco ni reloj); los plazos de Shalom solo van en `crates/shalom-core/src/config.rs`; no se resuelven captchas, no se crean guías solas, no se guardan contraseñas y no se mandan WhatsApp automáticos.
