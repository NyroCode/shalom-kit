//! API de shalom-kit en Cloudflare Workers + D1.
//!
//! El asistente web (carpeta `web/`) lo sirve Cloudflare como archivos estáticos.
//! Este Worker solo atiende `/api/*` y la revisión diaria de plazos (cron).
//!
//! Seguridad: todo `/api/*` menos `/api/salud` pide `Authorization: Bearer <API_TOKEN>`.
//! Los pedidos tienen DNI y celulares: no quites esa revisión.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use shalom_core::{
    agencias, cobros, csv, lotes, mensajes, plazos, validar, Agencia, EstadoEnvio, Evento,
    FuenteEvento, Guia, Pago, Pedido, Problema, Reglas,
};
use worker::*;

mod extras;
mod mcp;
mod trabajos;

fn ahora() -> String {
    // Hora de Lima (UTC-5, sin horario de verano): así las fechas se leen como las ve la tienda.
    let ms = Date::now().as_millis() as i64;
    let utc = chrono::DateTime::from_timestamp_millis(ms).unwrap_or_default();
    utc.with_timezone(&chrono::FixedOffset::west_opt(5 * 3600).expect("zona válida"))
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

fn error(mensaje: &str, status: u16) -> Result<Response> {
    Ok(Response::from_json(&json!({ "error": mensaje }))?.with_status(status))
}

#[derive(Deserialize)]
struct FilaDatos {
    datos: String,
}

// ---------- acceso a datos ----------

async fn leer_pedido(db: &D1Database, codigo: &str) -> Result<Option<Pedido>> {
    let fila: Option<FilaDatos> = db
        .prepare("SELECT datos FROM pedidos WHERE codigo = ?1")
        .bind(&[codigo.into()])?
        .first(None)
        .await?;
    Ok(fila.and_then(|f| serde_json::from_str(&f.datos).ok()))
}

async fn guardar_pedido(db: &D1Database, p: &Pedido) -> Result<()> {
    let datos = serde_json::to_string(p)?;
    db.prepare(
        "INSERT INTO pedidos (codigo, estado, documento, numero_guia, actualizado_en, datos) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(codigo) DO UPDATE SET estado = excluded.estado, documento = excluded.documento,
           numero_guia = excluded.numero_guia, actualizado_en = excluded.actualizado_en, datos = excluded.datos",
    )
    .bind(&[
        p.codigo.as_str().into(),
        p.estado.texto().into(),
        p.destinatario.documento.as_str().into(),
        p.guia.as_ref().map(|g| g.numero.as_str()).unwrap_or("").into(),
        ahora().into(),
        datos.into(),
    ])?
    .run()
    .await?;
    Ok(())
}

async fn listar_pedidos(db: &D1Database, estado: Option<&str>) -> Result<Vec<Pedido>> {
    let r = match estado {
        Some(e) => db.prepare("SELECT datos FROM pedidos WHERE estado = ?1 ORDER BY actualizado_en DESC LIMIT 2000").bind(&[e.into()])?.all().await?,
        None => db.prepare("SELECT datos FROM pedidos WHERE estado != 'anulado' ORDER BY actualizado_en DESC LIMIT 2000").all().await?,
    };
    Ok(r.results::<FilaDatos>()?
        .into_iter()
        .filter_map(|f| serde_json::from_str(&f.datos).ok())
        .collect())
}

async fn catalogo(db: &D1Database) -> Result<Vec<Agencia>> {
    let r = db.prepare("SELECT datos FROM agencias").all().await?;
    Ok(r.results::<FilaDatos>()?
        .into_iter()
        .filter_map(|f| serde_json::from_str(&f.datos).ok())
        .collect())
}

/// Pasa a "listo" si ya no le falta nada; a "borrador" si le falta algo.
fn recalcular_listo(mut p: Pedido) -> Pedido {
    if matches!(p.estado, EstadoEnvio::Borrador | EstadoEnvio::Listo) {
        let destino = if validar::validar_pedido(&p).is_empty() {
            EstadoEnvio::Listo
        } else {
            EstadoEnvio::Borrador
        };
        if destino != p.estado {
            p.estado = destino;
            p.eventos.push(Evento {
                estado: destino,
                fecha: ahora(),
                fuente: FuenteEvento::Sistema,
                detalle: None,
            });
        }
    }
    p
}

/// Anota un estado nuevo, guarda el pedido y avisa al webhook si cambió.
/// Lo usan la ruta de estado, la IA y la cola de trabajos: así todos dejan el mismo rastro.
async fn anotar_estado(
    db: &D1Database,
    p: &Pedido,
    evento: Evento,
) -> Result<std::result::Result<Pedido, String>> {
    match plazos::registrar_estado(p, evento) {
        Ok(nuevo) => {
            guardar_pedido(db, &nuevo).await?;
            extras::avisar_cambio(db, p.estado, &nuevo).await;
            Ok(Ok(nuevo))
        }
        Err(e) => Ok(Err(e)),
    }
}

/// Por qué no se pudo poner una guía.
enum FalloGuia {
    /// Número o código mal escritos.
    Problemas(Vec<Problema>),
    /// El pedido no puede pasar a "guía creada" (por ejemplo, sigue en borrador).
    Estado(String),
}

/// Le pone su N° de orden y código a un pedido, lo pasa a "guía creada" y avisa al webhook.
async fn anotar_guia(
    db: &D1Database,
    mut p: Pedido,
    numero: &str,
    codigo: &str,
    fuente: FuenteEvento,
    detalle: Option<String>,
) -> Result<std::result::Result<Pedido, FalloGuia>> {
    let (numero, codigo) = (numero.trim(), codigo.trim());
    let problemas = validar::validar_numero_guia(numero, codigo);
    if !problemas.is_empty() {
        return Ok(Err(FalloGuia::Problemas(problemas)));
    }
    let antes = p.estado;
    p.guia = Some(Guia {
        numero: numero.into(),
        codigo: codigo.to_uppercase(),
    });
    match plazos::registrar_estado(
        &p,
        Evento {
            estado: EstadoEnvio::GuiaCreada,
            fecha: ahora(),
            fuente,
            detalle,
        },
    ) {
        Ok(nuevo) => {
            guardar_pedido(db, &nuevo).await?;
            extras::avisar_cambio(db, antes, &nuevo).await;
            Ok(Ok(nuevo))
        }
        Err(e) => Ok(Err(FalloGuia::Estado(e))),
    }
}

/// Reemplaza todo el catálogo de agencias.
async fn reemplazar_agencias(db: &D1Database, agencias: &[Agencia]) -> Result<()> {
    let mut lote = vec![db.prepare("DELETE FROM agencias")];
    for a in agencias {
        lote.push(
            db.prepare("INSERT INTO agencias (id, datos) VALUES (?1, ?2)")
                .bind(&[a.id.as_str().into(), serde_json::to_string(a)?.into()])?,
        );
    }
    db.batch(lote).await?;
    Ok(())
}

/// Compara en tiempo constante para no filtrar el token por tiempos de respuesta.
fn token_ok(req: &Request, esperado: &str) -> bool {
    let dado = req
        .headers()
        .get("authorization")
        .ok()
        .flatten()
        .unwrap_or_default();
    let dado = dado.strip_prefix("Bearer ").unwrap_or("");
    !esperado.is_empty()
        && dado.len() == esperado.len()
        && dado
            .bytes()
            .zip(esperado.bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
}

fn db(ctx: &RouteContext<()>) -> Result<D1Database> {
    ctx.env.d1("DB")
}

fn codigo(ctx: &RouteContext<()>) -> String {
    ctx.param("codigo").cloned().unwrap_or_default()
}

#[derive(Deserialize)]
struct CambioEstado {
    estado: EstadoEnvio,
    detalle: Option<String>,
    fecha: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct NuevaGuia {
    numero: String,
    codigo: String,
}

#[event(fetch)]
async fn fetch(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    let ruta = req.path();
    if !ruta.starts_with("/api/") {
        return error("No encontrado.", 404);
    }
    if ruta != "/api/salud" {
        let token = env
            .secret("API_TOKEN")
            .map(|s| s.to_string())
            .unwrap_or_default();
        if !token_ok(&req, &token) {
            return error("Falta el token o no es válido.", 401);
        }
    }

    Router::new()
        .get("/api/salud", |_, _| Response::from_json(&json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") })))
        .get_async("/api/pedidos", |req, ctx| async move {
            let url = req.url()?;
            let estado = url.query_pairs().find(|(k, _)| k == "estado").map(|(_, v)| v.to_string());
            Response::from_json(&listar_pedidos(&db(&ctx)?, estado.as_deref()).await?)
        })
        .post_async("/api/pedidos", |mut req, ctx| async move {
            let v: Value = match req.json().await {
                Ok(v) => v,
                Err(_) => return error("El cuerpo debe ser un pedido o una lista de pedidos en JSON.", 400),
            };
            let lista = if v.is_array() { v } else { Value::Array(vec![v]) };
            let pedidos: Vec<Pedido> = match serde_json::from_value(lista) {
                Ok(p) => p,
                Err(e) => return error(&format!("Pedido inválido: {e}"), 400),
            };
            let d = db(&ctx)?;
            for p in &pedidos {
                guardar_pedido(&d, &recalcular_listo(p.clone())).await?;
            }
            Ok(Response::from_json(&json!({ "guardados": pedidos.len() }))?.with_status(201))
        })
        .post_async("/api/importar", |mut req, ctx| async move {
            let texto = req.text().await?;
            let filas = match csv::leer_csv(&texto) {
                Ok(f) => f,
                Err(e) => return error(&e, 400),
            };
            let imp = csv::pedidos_desde_filas(&filas, &ahora());
            let d = db(&ctx)?;
            let mut errores: Vec<Value> = imp.errores.iter().map(|e| json!(e)).collect();
            let mut importados = 0;
            for p in imp.pedidos {
                if leer_pedido(&d, &p.codigo).await?.is_some() {
                    errores.push(json!({ "fila": 0, "campo": "codigo", "mensaje": format!("{} ya existe: no se sobrescribe.", p.codigo) }));
                    continue;
                }
                guardar_pedido(&d, &recalcular_listo(p)).await?;
                importados += 1;
            }
            Response::from_json(&json!({ "importados": importados, "errores": errores }))
        })
        .get_async("/api/pedidos/:codigo", |_, ctx| async move {
            match leer_pedido(&db(&ctx)?, &codigo(&ctx)).await? {
                Some(p) => {
                    let problemas = validar::validar_pedido(&p);
                    let mut v = serde_json::to_value(&p)?;
                    v["problemas"] = json!(problemas);
                    Response::from_json(&v)
                }
                None => error("No existe ese pedido.", 404),
            }
        })
        .post_async("/api/pedidos/:codigo/estado", |mut req, ctx| async move {
            let d = db(&ctx)?;
            let Some(p) = leer_pedido(&d, &codigo(&ctx)).await? else { return error("No existe ese pedido.", 404) };
            let Ok(c) = req.json::<CambioEstado>().await else { return error("Manda {\"estado\": \"en_transito\"} (u otro estado).", 400) };
            match anotar_estado(&d, &p, Evento { estado: c.estado, fecha: c.fecha.unwrap_or_else(ahora), fuente: FuenteEvento::Manual, detalle: c.detalle }).await? {
                Ok(nuevo) => Response::from_json(&nuevo),
                Err(e) => error(&e, 409),
            }
        })
        .post_async("/api/pedidos/:codigo/guia", |mut req, ctx| async move {
            let d = db(&ctx)?;
            let Some(p) = leer_pedido(&d, &codigo(&ctx)).await? else { return error("No existe ese pedido.", 404) };
            let Ok(g) = req.json::<NuevaGuia>().await else { return error("Manda {\"numero\": \"...\", \"codigo\": \"...\"}.", 400) };
            match anotar_guia(&d, p, &g.numero, &g.codigo, FuenteEvento::Manual, None).await? {
                Ok(nuevo) => Response::from_json(&nuevo),
                Err(FalloGuia::Problemas(problemas)) => Ok(Response::from_json(&json!({ "problemas": problemas }))?.with_status(400)),
                Err(FalloGuia::Estado(e)) => error(&e, 409),
            }
        })
        .post_async("/api/pedidos/:codigo/pago", |mut req, ctx| async move {
            let d = db(&ctx)?;
            let Some(mut p) = leer_pedido(&d, &codigo(&ctx)).await? else { return error("No existe ese pedido.", 404) };
            let Ok(mut pago) = req.json::<Pago>().await else { return error("Manda {\"monto\": 20, \"medio\": \"yape\"}.", 400) };
            if pago.monto.is_nan() || pago.monto <= 0.0 {
                return error("El monto debe ser mayor que 0.", 400);
            }
            if pago.fecha.is_empty() {
                pago.fecha = ahora();
            }
            p.pagos.push(pago);
            guardar_pedido(&d, &p).await?;
            Response::from_json(&p)
        })
        .get_async("/api/pedidos/:codigo/mensaje", |req, ctx| async move {
            let d = db(&ctx)?;
            let Some(p) = leer_pedido(&d, &codigo(&ctx)).await? else { return error("No existe ese pedido.", 404) };
            let url = req.url()?;
            let tipo = match url.query_pairs().find(|(k, _)| k == "tipo") {
                Some((_, t)) => mensajes::TipoMensaje::desde_texto(&t),
                None => mensajes::mensaje_para_estado(&p),
            };
            let Some(tipo) = tipo else { return error("No hay mensaje para este estado.", 404) };
            let cat = catalogo(&d).await?;
            let agencia = p.agencia_destino_id.as_deref().and_then(|id| cat.iter().find(|a| a.id == id));
            Response::from_json(&mensajes::armar_mensaje(&p, tipo, agencia, &Reglas::default(), None))
        })
        .post_async("/api/pedidos/:codigo/avisado", |_, ctx| async move {
            let d = db(&ctx)?;
            let Some(mut p) = leer_pedido(&d, &codigo(&ctx)).await? else { return error("No existe ese pedido.", 404) };
            p.eventos.push(Evento { estado: p.estado, fecha: ahora(), fuente: FuenteEvento::Sistema, detalle: Some(shalom_core::DETALLE_AVISO_LLEGADA.into()) });
            guardar_pedido(&d, &p).await?;
            Response::from_json(&p)
        })
        .get_async("/api/alertas", |_, ctx| async move {
            let ps = listar_pedidos(&db(&ctx)?, None).await?;
            let hoy = plazos::parsear_fecha(&ahora()).expect("fecha propia válida");
            Response::from_json(&plazos::alertas_del_dia(&ps, hoy, &Reglas::default()))
        })
        .get_async("/api/lote", |_, ctx| async move {
            let l = lotes::armar_lote(&listar_pedidos(&db(&ctx)?, None).await?, &Reglas::default());
            Response::from_json(&json!({
                "archivos": l.archivos.iter().map(|a| a.iter().map(|p| p.codigo.clone()).collect::<Vec<_>>()).collect::<Vec<_>>(),
                "apartados": l.apartados.iter().map(|a| json!({ "codigo": a.pedido.codigo, "problemas": a.problemas })).collect::<Vec<_>>(),
                "duplicados": l.duplicados,
            }))
        })
        .put_async("/api/agencias", |mut req, ctx| async move {
            let texto = req.text().await?;
            let agencias = match agencias::catalogo_desde_texto(&texto) {
                Ok(a) => a,
                Err(e) => return error(&e, 400),
            };
            reemplazar_agencias(&db(&ctx)?, &agencias).await?;
            Response::from_json(&json!({ "agencias": agencias.len() }))
        })
        .get_async("/api/agencias", |req, ctx| async move {
            let url = req.url()?;
            let q = |k: &str| url.query_pairs().find(|(c, _)| c == k).map(|(_, v)| v.to_string());
            let cat = catalogo(&db(&ctx)?).await?;
            if let (Some(lat), Some(lng)) = (q("lat").and_then(|v| v.parse().ok()), q("lng").and_then(|v| v.parse().ok())) {
                return Response::from_json(&agencias::agencias_cercanas(&cat, lat, lng, 5));
            }
            if let Some(r) = extras::filtrar_por_lugar(&cat, &url) {
                return r;
            }
            match q("q") {
                Some(t) => Response::from_json(&agencias::buscar_agencias(&cat, &t, 5)),
                None => Response::from_json(&cat),
            }
        })
        .post_async("/api/conciliar", |mut req, ctx| async move {
            #[derive(Deserialize)]
            struct Cuerpo {
                movimientos: Vec<cobros::Movimiento>,
            }
            let Ok(c) = req.json::<Cuerpo>().await else { return error("Manda {\"movimientos\": [{\"id\", \"monto\", \"nota\"}]}.", 400) };
            Response::from_json(&cobros::conciliar(&listar_pedidos(&db(&ctx)?, None).await?, &c.movimientos))
        })
        .get_async("/api/agencias/ubigeo", |_, ctx| async move { extras::ubigeo(db(&ctx)?).await })
        .get_async("/api/pedidos/:codigo/rotulo", |req, ctx| async move {
            let d = db(&ctx)?;
            let Some(p) = leer_pedido(&d, &codigo(&ctx)).await? else { return error("No existe ese pedido.", 404) };
            extras::rotulo_pdf(req, d, p).await
        })
        .put_async("/api/webhooks", |req, ctx| async move { extras::put_webhook(req, db(&ctx)?).await })
        .get_async("/api/webhooks", |_, ctx| async move { extras::get_webhook(db(&ctx)?).await })
        .delete_async("/api/webhooks", |_, ctx| async move { extras::delete_webhook(db(&ctx)?).await })
        .get_async("/api/webhooks/entregas", |_, ctx| async move { extras::entregas(db(&ctx)?).await })
        .post_async("/api/webhooks/prueba", |_, ctx| async move { extras::probar_webhook(db(&ctx)?).await })
        .put_async("/api/tarifas", |req, ctx| async move { extras::put_tarifas(req, db(&ctx)?).await })
        .get_async("/api/tarifas", |_, ctx| async move { extras::get_tarifas(db(&ctx)?).await })
        .delete_async("/api/tarifas", |_, ctx| async move {
            db(&ctx)?.prepare("DELETE FROM ajustes WHERE clave = 'tarifas'").run().await?;
            Response::from_json(&serde_json::json!({ "borrado": true }))
        })
        .get_async("/api/cotizar", |req, ctx| async move { extras::cotizar(req, db(&ctx)?).await })
        .get_async("/api/dni/:dni", |_, ctx| async move {
            let n = ctx.param("dni").cloned().unwrap_or_default();
            extras::dni_http(&ctx.env, &n).await
        })
        // Cola de trabajos para el agente (Chrome en la PC de la tienda). Ver docs/agente.md.
        .get_async("/api/agente/trabajo", |req, ctx| async move { trabajos::tomar(req, db(&ctx)?).await })
        .post_async("/api/agente/trabajo/:id", |req, ctx| async move {
            let id = ctx.param("id").cloned().unwrap_or_default();
            trabajos::responder(req, db(&ctx)?, &id).await
        })
        .get_async("/api/agente", |_, ctx| async move { trabajos::estado_agente(db(&ctx)?).await })
        .post_async("/api/trabajos", |req, ctx| async move { trabajos::post_trabajo(req, db(&ctx)?).await })
        .get_async("/api/trabajos/:id", |_, ctx| async move {
            let id = ctx.param("id").cloned().unwrap_or_default();
            trabajos::get_trabajo(db(&ctx)?, &id).await
        })
        .post_async("/api/rastrear", |req, ctx| async move { trabajos::post_rastrear(req, db(&ctx)?).await })
        .get_async("/api/cotizar/shalom", |req, ctx| async move { trabajos::get_cotizar_shalom(req, db(&ctx)?).await })
        // Para conectar una IA (cliente MCP por HTTP). Ver docs/ia.md.
        .post_async("/api/mcp", |req, ctx| async move { mcp::post(req, db(&ctx)?, &ctx.env).await })
        .get("/api/mcp", |_, _| error("Usa POST con JSON-RPC (cliente MCP).", 405))
        .or_else_any_method("/api/*ruta", |_, _| error("Ruta no encontrada.", 404))
        .run(req, env)
        .await
}

/// Cron diario: calcula las alertas y, si hay webhook, las manda.
#[event(scheduled)]
async fn programado(_evento: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
    let Ok(d) = env.d1("DB") else { return };
    let Ok(ps) = listar_pedidos(&d, None).await else {
        return;
    };
    let Some(hoy) = plazos::parsear_fecha(&ahora()) else {
        return;
    };
    let alertas = plazos::alertas_del_dia(&ps, hoy, &Reglas::default());
    let url = env
        .var("WEBHOOK_ALERTAS")
        .map(|v| v.to_string())
        .unwrap_or_default();
    if url.is_empty() || alertas.is_empty() {
        return;
    }
    let cabeceras = Headers::new();
    let _ = cabeceras.set("content-type", "application/json");
    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_headers(cabeceras)
        .with_body(Some(json!({ "alertas": alertas }).to_string().into()));
    if let Ok(r) = Request::new_with_init(&url, &init) {
        if let Err(e) = Fetch::Request(r).send().await {
            console_error!("No pude mandar las alertas al webhook: {e}");
        }
    }
}
