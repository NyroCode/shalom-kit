//! Cola de trabajos para el agente: `shalom-kit agente` corriendo en la PC de la tienda,
//! con Chrome. El Worker no puede abrir un navegador, así que deja aquí lo que necesita
//! uno (rastrear en la página pública, la tarifa real, Shalom Pro) y el agente lo toma.
//!
//! Estados de un trabajo: `pendiente` → `tomado` → `listo` o `error`.
//! Protocolo completo en `docs/agente.md`.

use std::collections::HashSet;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Map, Value};
use shalom_core::{agencias, plazos, validar, EstadoEnvio, Evento, FuenteEvento, Pedido};
use worker::*;

use crate::{
    ahora, anotar_estado, anotar_guia, error, extras, leer_pedido, reemplazar_agencias, FalloGuia,
    FilaDatos,
};

/// Tipos de trabajo que entiende el agente.
pub const TIPOS: &[&str] = &[
    "rastrear",
    "rastrear_lote",
    "cotizar_shalom",
    "agencias_oficiales",
    "pro_pendientes",
    "pro_historial",
    "pro_comprobantes",
    "pro_rotulo",
    "pro_subir_lote",
    "pro_cambiar_clave",
];

/// Lo más que la API espera la respuesta del agente en una sola llamada.
pub const ESPERA_MAX: u64 = 25;
const MAX_GUIAS: usize = 50;
/// Un pendiente que nadie toma en este tiempo pasa a error.
const VENCE_PENDIENTE_S: i64 = 15 * 60;
/// Un tomado que no vuelve en este tiempo pasa a error.
const VENCE_TOMADO_S: i64 = 10 * 60;
/// El agente cuenta como conectado si preguntó en este tiempo.
const CONECTADO_S: i64 = 90;
/// Los trabajos terminados se borran pasado este tiempo (un rótulo en PDF pesa).
const GUARDAR_TERMINADOS_S: i64 = 7 * 24 * 3600;

const SIN_AGENTE: &str =
    "No hay un agente conectado: abre shalom-kit agente en la PC de la tienda.";
const SIN_RESPUESTA: &str = "El agente no terminó el trabajo.";

type Validado<T> = std::result::Result<T, String>;

#[derive(Deserialize)]
struct Fila {
    id: String,
    tipo: String,
    datos: String,
    estado: String,
    resultado: Option<String>,
    error: Option<String>,
    codigo_error: Option<String>,
}

impl Fila {
    fn terminado(&self) -> bool {
        matches!(self.estado.as_str(), "listo" | "error")
    }

    /// Lo que ve la tienda, la API o la IA: `{id, tipo, estado, resultado?, error?, codigo?}`.
    fn vista(&self) -> Value {
        let mut v = json!({ "id": self.id, "tipo": self.tipo, "estado": self.estado });
        if let Some(r) = self
            .resultado
            .as_deref()
            .and_then(|r| serde_json::from_str::<Value>(r).ok())
        {
            v["resultado"] = r;
        }
        if let Some(e) = &self.error {
            v["error"] = json!(e);
        }
        if let Some(c) = &self.codigo_error {
            v["codigo"] = json!(c);
        }
        v
    }
}

// ---------- utilidades ----------

/// La hora de Lima de hace `segundos`, en el mismo formato que `ahora()`, para comparar como texto.
fn hace(segundos: i64) -> String {
    let ahora = plazos::parsear_fecha(&ahora()).expect("fecha propia válida");
    (ahora - chrono::Duration::seconds(segundos))
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

fn id_nuevo() -> String {
    let mut b = [0u8; 12];
    getrandom::getrandom(&mut b).expect("crypto.getRandomValues disponible");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Texto de un campo que puede venir como texto o como número.
fn texto(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn verdadero(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() == Some(1.0),
        Value::String(s) => matches!(s.trim(), "1" | "true" | "si" | "sí"),
        _ => false,
    }
}

fn corto(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// Convierte la fecha que publica Shalom ("14/11/26 16:40") a ISO con zona de Lima.
/// Si no se entiende o queda en el futuro, `None`.
fn fecha_shalom(desde: &str) -> Option<String> {
    let t = desde.trim();
    let n = chrono::NaiveDateTime::parse_from_str(t, "%d/%m/%y %H:%M")
        .or_else(|_| chrono::NaiveDateTime::parse_from_str(t, "%d/%m/%Y %H:%M"))
        .ok()?;
    let lima = chrono::FixedOffset::west_opt(5 * 3600)?;
    let f = n.and_local_timezone(lima).single()?;
    let ahora = plazos::parsear_fecha(&ahora())?;
    (f <= ahora).then(|| f.to_rfc3339_opts(chrono::SecondsFormat::Secs, false))
}

// ---------- base de datos ----------

/// Vence lo que quedó colgado y borra lo terminado hace mucho. Corre en cada llamada de la cola.
async fn vencer(db: &D1Database) -> Result<()> {
    let ya = ahora();
    db.batch(vec![
        db.prepare("UPDATE trabajos SET estado = 'error', error = ?1, codigo_error = 'sin_agente', terminado_en = ?2 WHERE estado = 'pendiente' AND creado_en < ?3")
            .bind(&[SIN_AGENTE.into(), ya.as_str().into(), hace(VENCE_PENDIENTE_S).into()])?,
        db.prepare("UPDATE trabajos SET estado = 'error', error = ?1, codigo_error = 'sin_respuesta', terminado_en = ?2 WHERE estado = 'tomado' AND tomado_en < ?3")
            .bind(&[SIN_RESPUESTA.into(), ya.as_str().into(), hace(VENCE_TOMADO_S).into()])?,
        db.prepare("DELETE FROM trabajos WHERE estado IN ('listo', 'error') AND terminado_en < ?1")
            .bind(&[hace(GUARDAR_TERMINADOS_S).into()])?,
    ])
    .await?;
    Ok(())
}

async fn leer(db: &D1Database, id: &str) -> Result<Option<Fila>> {
    db.prepare("SELECT id, tipo, datos, estado, resultado, error, codigo_error FROM trabajos WHERE id = ?1")
        .bind(&[id.into()])?
        .first(None)
        .await
}

async fn crear(db: &D1Database, tipo: &str, datos: &Value) -> Result<String> {
    let id = id_nuevo();
    db.prepare("INSERT INTO trabajos (id, tipo, datos, estado, creado_en) VALUES (?1, ?2, ?3, 'pendiente', ?4)")
        .bind(&[id.as_str().into(), tipo.into(), datos.to_string().into(), ahora().into()])?
        .run()
        .await?;
    Ok(id)
}

/// Revisa la base cada segundo hasta que el trabajo termine o pasen `segundos`.
async fn esperar(db: &D1Database, id: &str, segundos: u64) -> Result<Option<Fila>> {
    let mut f = leer(db, id).await?;
    for _ in 0..segundos.min(ESPERA_MAX) {
        if f.as_ref().is_none_or(Fila::terminado) {
            break;
        }
        Delay::from(Duration::from_secs(1)).await;
        f = leer(db, id).await?;
    }
    Ok(f)
}

// ---------- validación ----------

/// Valida un `{numero, codigo}` y lo devuelve limpio (código en mayúsculas).
fn guia(v: &Value) -> Validado<Value> {
    let (numero, codigo) = (texto(&v["numero"]), texto(&v["codigo"]));
    let problemas = validar::validar_numero_guia(&numero, &codigo);
    if !problemas.is_empty() {
        let m: Vec<String> = problemas.into_iter().map(|p| p.mensaje).collect();
        return Err(m.join(" "));
    }
    Ok(json!({ "numero": numero, "codigo": codigo.to_uppercase() }))
}

fn orden_valida(v: &Value) -> Validado<String> {
    let orden = texto(v);
    if (6..=12).contains(&orden.len()) && orden.bytes().all(|b| b.is_ascii_digit()) {
        Ok(orden)
    } else {
        Err("El número de orden tiene de 6 a 12 dígitos.".into())
    }
}

/// Revisa los datos de un trabajo y los devuelve normalizados, o el motivo del rechazo.
async fn validar_datos(db: &D1Database, tipo: &str, datos: Value) -> Result<Validado<Value>> {
    if !TIPOS.contains(&tipo) {
        return Ok(Err(format!(
            "Tipo de trabajo desconocido: \"{tipo}\". Usa uno de: {}.",
            TIPOS.join(", ")
        )));
    }
    let d = match datos {
        Value::Null => Map::new(),
        Value::Object(m) => m,
        _ => return Ok(Err("\"datos\" debe ser un objeto JSON.".into())),
    };
    let v = Value::Object(d);
    let r = match tipo {
        "rastrear" => guia(&v),
        "rastrear_lote" => match v["guias"].as_array() {
            Some(gs) if !gs.is_empty() && gs.len() <= MAX_GUIAS => gs
                .iter()
                .enumerate()
                .map(|(i, g)| guia(g).map_err(|e| format!("Guía {}: {e}", i + 1)))
                .collect::<Validado<Vec<Value>>>()
                .map(|gs| json!({ "guias": gs })),
            _ => Err(format!(
                "Manda \"guias\": de 1 a {MAX_GUIAS} {{\"numero\", \"codigo\"}}."
            )),
        },
        "cotizar_shalom" => {
            let (origen, destino) = (texto(&v["origen"]), texto(&v["destino"]));
            if origen.is_empty() || destino.is_empty() {
                Err("Faltan \"origen\" y \"destino\" (por ejemplo, Arequipa y Lima).".into())
            } else {
                Ok(json!({ "origen": origen, "destino": destino, "aereo": verdadero(&v["aereo"]) }))
            }
        }
        "agencias_oficiales" => Ok(json!({ "guardar": verdadero(&v["guardar"]) })),
        "pro_pendientes" | "pro_historial" | "pro_comprobantes" => Ok(json!({})),
        "pro_rotulo" => orden_valida(&v["orden"]).map(|orden| json!({ "orden": orden })),
        "pro_cambiar_clave" => orden_valida(&v["orden"]).and_then(|orden| {
            let clave = texto(&v["clave"]);
            match validar::problema_clave(Some(&clave)) {
                Some(m) => Err(m.to_string()),
                None => Ok(json!({ "orden": orden, "clave": clave })),
            }
        }),
        "pro_subir_lote" => {
            let mut codigos: Vec<String> = Vec::new();
            for c in v["codigos"].as_array().into_iter().flatten() {
                let c = texto(c);
                if !c.is_empty() && !codigos.contains(&c) {
                    codigos.push(c);
                }
            }
            if codigos.is_empty() || codigos.len() > MAX_GUIAS {
                return Ok(Err(format!(
                    "Manda \"codigos\": de 1 a {MAX_GUIAS} códigos de pedido."
                )));
            }
            let marcas = vec!["?"; codigos.len()].join(", ");
            let enlazados: Vec<_> = codigos.iter().map(|c| c.as_str().into()).collect();
            #[derive(Deserialize)]
            struct Codigo {
                codigo: String,
            }
            let existen: HashSet<String> = db
                .prepare(format!(
                    "SELECT codigo FROM pedidos WHERE codigo IN ({marcas})"
                ))
                .bind(&enlazados)?
                .all()
                .await?
                .results::<Codigo>()?
                .into_iter()
                .map(|f| f.codigo)
                .collect();
            let faltan: Vec<&str> = codigos
                .iter()
                .filter(|c| !existen.contains(*c))
                .map(String::as_str)
                .collect();
            if faltan.is_empty() {
                Ok(json!({ "codigos": codigos, "registrar": verdadero(&v["registrar"]) }))
            } else {
                Err(format!("No existen estos pedidos: {}.", faltan.join(", ")))
            }
        }
        _ => unreachable!("tipo revisado arriba"),
    };
    Ok(r)
}

// ---------- crear y esperar (API e IA) ----------

/// Crea un trabajo y espera hasta `segundos` (máximo 25) su resultado.
/// `Err` = datos inválidos, con el motivo en castellano.
pub async fn crear_y_esperar(
    db: &D1Database,
    tipo: &str,
    datos: Value,
    segundos: u64,
) -> Result<Validado<Value>> {
    vencer(db).await?;
    let datos = match validar_datos(db, tipo, datos).await? {
        Ok(d) => d,
        Err(e) => return Ok(Err(e)),
    };
    let id = crear(db, tipo, &datos).await?;
    Ok(Ok(match esperar(db, &id, segundos).await? {
        Some(f) => f.vista(),
        None => json!({ "id": id, "tipo": tipo, "estado": "pendiente" }),
    }))
}

fn respuesta_trabajo(r: Validado<Value>) -> Result<Response> {
    match r {
        Ok(v) => {
            let terminado = matches!(v["estado"].as_str(), Some("listo" | "error"));
            // 202: todavía no hay resultado; se consulta con GET /api/trabajos/{id}.
            Ok(Response::from_json(&v)?.with_status(if terminado { 200 } else { 202 }))
        }
        Err(e) => error(&e, 400),
    }
}

/// POST /api/trabajos con `{"tipo", "datos", "esperar"}`.
pub async fn post_trabajo(mut req: Request, db: D1Database) -> Result<Response> {
    let Ok(c) = req.json::<Value>().await else {
        return error("Manda {\"tipo\": \"rastrear\", \"datos\": {\"numero\": \"...\", \"codigo\": \"...\"}, \"esperar\": 25}.", 400);
    };
    let tipo = c["tipo"].as_str().unwrap_or("").trim().to_string();
    let segundos = c["esperar"]
        .as_f64()
        .map(|s| s.clamp(0.0, ESPERA_MAX as f64) as u64)
        .unwrap_or(ESPERA_MAX);
    respuesta_trabajo(crear_y_esperar(&db, &tipo, c["datos"].clone(), segundos).await?)
}

/// GET /api/trabajos/{id}.
pub async fn get_trabajo(db: D1Database, id: &str) -> Result<Response> {
    vencer(&db).await?;
    match leer(&db, id).await? {
        Some(f) => Response::from_json(&f.vista()),
        None => error(
            "No existe ese trabajo (los terminados se borran a los 7 días).",
            404,
        ),
    }
}

/// POST /api/rastrear con `{"numero", "codigo"}`: atajo de un trabajo `rastrear`.
pub async fn post_rastrear(mut req: Request, db: D1Database) -> Result<Response> {
    let Ok(c) = req.json::<Value>().await else {
        return error("Manda {\"numero\": \"...\", \"codigo\": \"...\"}.", 400);
    };
    respuesta_trabajo(crear_y_esperar(&db, "rastrear", c, ESPERA_MAX).await?)
}

/// GET /api/cotizar/shalom?origen=&destino=&aereo=1: atajo de un trabajo `cotizar_shalom`.
pub async fn get_cotizar_shalom(req: Request, db: D1Database) -> Result<Response> {
    let url = req.url()?;
    let q = |k: &str| {
        url.query_pairs()
            .find(|(c, _)| c == k)
            .map(|(_, v)| v.to_string())
            .unwrap_or_default()
    };
    let datos = json!({ "origen": q("origen"), "destino": q("destino"), "aereo": q("aereo") });
    respuesta_trabajo(crear_y_esperar(&db, "cotizar_shalom", datos, ESPERA_MAX).await?)
}

// ---------- el agente ----------

/// Estado del agente: `{conectado, visto_en, version, pro, registrar, pendientes}`.
pub async fn agente(db: &D1Database) -> Result<Value> {
    vencer(db).await?;
    let a = extras::leer_ajuste(db, "agente")
        .await?
        .unwrap_or(json!({}));
    let visto = a["visto_en"].as_str().and_then(plazos::parsear_fecha);
    let ahora = plazos::parsear_fecha(&ahora()).expect("fecha propia válida");
    #[derive(Deserialize)]
    struct Cuenta {
        n: u32,
    }
    let pendientes = db
        .prepare("SELECT COUNT(*) AS n FROM trabajos WHERE estado = 'pendiente'")
        .first::<Cuenta>(None)
        .await?
        .map(|c| c.n)
        .unwrap_or(0);
    Ok(json!({
        "conectado": visto.is_some_and(|v| (ahora - v).num_seconds() <= CONECTADO_S),
        "visto_en": a.get("visto_en").cloned().unwrap_or(Value::Null),
        "version": a.get("version").cloned().unwrap_or(Value::Null),
        "pro": a["pro"].as_bool().unwrap_or(false),
        "registrar": a["registrar"].as_bool().unwrap_or(false),
        "pendientes": pendientes,
    }))
}

/// GET /api/agente.
pub async fn estado_agente(db: D1Database) -> Result<Response> {
    Response::from_json(&agente(&db).await?)
}

/// GET /api/agente/trabajo?version=&pro=&registrar=: el agente toma el pendiente más antiguo.
pub async fn tomar(req: Request, db: D1Database) -> Result<Response> {
    let url = req.url()?;
    let q = |k: &str| {
        url.query_pairs()
            .find(|(c, _)| c == k)
            .map(|(_, v)| v.to_string())
            .unwrap_or_default()
    };
    let ya = ahora();
    extras::guardar_ajuste(
        &db,
        "agente",
        &json!({
            "visto_en": ya,
            "version": corto(&q("version"), 40),
            "pro": verdadero(&json!(q("pro"))),
            "registrar": verdadero(&json!(q("registrar"))),
        }),
    )
    .await?;
    vencer(&db).await?;
    // Una sola sentencia: D1 las corre de a una, así dos agentes nunca toman el mismo trabajo.
    let tomado: Option<Fila> = db
        .prepare(
            "UPDATE trabajos SET estado = 'tomado', tomado_en = ?1
             WHERE id = (SELECT id FROM trabajos WHERE estado = 'pendiente' ORDER BY creado_en, rowid LIMIT 1)
               AND estado = 'pendiente'
             RETURNING id, tipo, datos, estado, resultado, error, codigo_error",
        )
        .bind(&[ya.into()])?
        .first(None)
        .await?;
    match tomado {
        Some(f) => Response::from_json(&json!({
            "id": f.id,
            "tipo": f.tipo,
            "datos": serde_json::from_str::<Value>(&f.datos).unwrap_or(json!({})),
        })),
        None => Ok(Response::empty()?.with_status(204)),
    }
}

/// POST /api/agente/trabajo/{id} con `{"ok": true, "resultado"}` o `{"ok": false, "error", "codigo"}`.
pub async fn responder(mut req: Request, db: D1Database, id: &str) -> Result<Response> {
    let Ok(c) = req.json::<Value>().await else {
        return error("Manda {\"ok\": true, \"resultado\": {...}} o {\"ok\": false, \"error\": \"...\", \"codigo\": \"...\"}.", 400);
    };
    let Some(ok) = c["ok"].as_bool() else {
        return error("Falta \"ok\" (true o false).", 400);
    };
    if ok && c.get("resultado").is_none_or(Value::is_null) {
        return error("Falta \"resultado\".", 400);
    }
    let Some(f) = leer(&db, id).await? else {
        return error("No existe ese trabajo.", 404);
    };
    if f.estado != "tomado" {
        return error(
            &format!("Ese trabajo ya no espera respuesta (está {}).", f.estado),
            409,
        );
    }
    let (estado, resultado, mensaje, codigo) = if ok {
        let mut resultado = c["resultado"].clone();
        let datos: Value = serde_json::from_str(&f.datos).unwrap_or(json!({}));
        // Un fallo al anotar no tira el resultado: queda guardado y se ve en el registro.
        match aplicar(&db, &f.tipo, &datos, &resultado).await {
            Ok(aplicado) if !aplicado.is_empty() => {
                if let Some(o) = resultado.as_object_mut() {
                    o.insert("aplicado".into(), Value::Array(aplicado));
                }
            }
            Ok(_) => {}
            Err(e) => console_error!("No pude anotar el resultado del trabajo {id}: {e}"),
        }
        ("listo", Some(resultado.to_string()), None, None)
    } else {
        let mensaje = Some(
            c["error"]
                .as_str()
                .map(|e| corto(e.trim(), 500))
                .filter(|e| !e.is_empty())
                .unwrap_or_else(|| "El agente no pudo hacer el trabajo.".into()),
        );
        let codigo = c["codigo"]
            .as_str()
            .map(str::trim)
            .filter(|k| {
                !k.is_empty()
                    && k.len() <= 40
                    && k.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
            })
            .map(String::from);
        ("error", None, mensaje, codigo)
    };
    let opcional = |v: Option<String>| {
        v.map(worker::wasm_bindgen::JsValue::from)
            .unwrap_or(worker::wasm_bindgen::JsValue::NULL)
    };
    let guardado: Option<Value> = db
        .prepare(
            "UPDATE trabajos SET estado = ?1, resultado = ?2, error = ?3, codigo_error = ?4, terminado_en = ?5
             WHERE id = ?6 AND estado = 'tomado' RETURNING id",
        )
        .bind(&[estado.into(), opcional(resultado), opcional(mensaje), opcional(codigo), ahora().into(), id.into()])?
        .first(None)
        .await?;
    if guardado.is_none() {
        return error("Ese trabajo ya no espera respuesta.", 409);
    }
    Response::from_json(&json!({ "id": id, "estado": estado }))
}

// ---------- qué hace la API con cada resultado ----------

/// Anota en los pedidos lo que trajo el agente. Devuelve qué cambió.
async fn aplicar(db: &D1Database, tipo: &str, datos: &Value, r: &Value) -> Result<Vec<Value>> {
    let mut hecho = Vec::new();
    match tipo {
        "rastrear" => {
            hecho.extend(
                aplicar_rastreo(db, &texto(&datos["numero"]), &texto(&datos["codigo"]), r).await?,
            );
        }
        "rastrear_lote" => {
            // Solo las guías que se pidieron.
            let pedidas: HashSet<(String, String)> = datos["guias"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|g| (texto(&g["numero"]), texto(&g["codigo"]).to_uppercase()))
                .collect();
            for g in r["guias"].as_array().into_iter().flatten() {
                let (numero, codigo) = (texto(&g["numero"]), texto(&g["codigo"]).to_uppercase());
                if pedidas.contains(&(numero.clone(), codigo.clone())) {
                    hecho.extend(aplicar_rastreo(db, &numero, &codigo, &g["resultado"]).await?);
                }
            }
        }
        "agencias_oficiales" if verdadero(&datos["guardar"]) => {
            let lista =
                agencias::catalogo_desde_texto(&r["agencias"].to_string()).unwrap_or_default();
            if lista.is_empty() {
                hecho.push(
                    json!({ "nota": "El catálogo vino vacío: no se reemplazó el que había." }),
                );
            } else {
                reemplazar_agencias(db, &lista).await?;
                hecho.push(json!({ "agencias_guardadas": lista.len() }));
            }
        }
        "pro_subir_lote" if r["registrado"].as_bool() == Some(true) => {
            hecho = aplicar_registro(db, datos, r).await?;
        }
        _ => {}
    }
    Ok(hecho)
}

/// Si la guía es de un pedido y el estado nuevo es un cambio posible, lo anota (y avisa al webhook).
async fn aplicar_rastreo(
    db: &D1Database,
    numero: &str,
    codigo: &str,
    r: &Value,
) -> Result<Option<Value>> {
    if r["ok"].as_bool() != Some(true) || numero.is_empty() {
        return Ok(None);
    }
    let Ok(nuevo) = serde_json::from_value::<EstadoEnvio>(r["estado"].clone()) else {
        return Ok(None);
    };
    let filas = db
        .prepare("SELECT datos FROM pedidos WHERE numero_guia = ?1")
        .bind(&[numero.into()])?
        .all()
        .await?
        .results::<FilaDatos>()?;
    for p in filas
        .into_iter()
        .filter_map(|f| serde_json::from_str::<Pedido>(&f.datos).ok())
    {
        let es_esta = p
            .guia
            .as_ref()
            .is_some_and(|g| g.codigo.eq_ignore_ascii_case(codigo));
        if !es_esta || p.estado == nuevo || !plazos::puede_pasar(p.estado, nuevo) {
            continue;
        }
        let detalle = match r["estado_shalom"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(s) => format!("rastreo del agente: {}", corto(s, 80)),
            None => "rastreo del agente".into(),
        };
        let fecha = r["desde"]
            .as_str()
            .and_then(fecha_shalom)
            .unwrap_or_else(ahora);
        let ev = Evento {
            estado: nuevo,
            fecha,
            fuente: FuenteEvento::RastreoPublico,
            detalle: Some(detalle),
        };
        if let Ok(hecho) = anotar_estado(db, &p, ev).await? {
            return Ok(Some(
                json!({ "codigo": hecho.codigo, "guia": numero, "antes": p.estado, "estado": hecho.estado }),
            ));
        }
    }
    Ok(None)
}

/// Le pone a cada pedido del lote su N° de orden y código, cruzando por documento.
async fn aplicar_registro(db: &D1Database, datos: &Value, r: &Value) -> Result<Vec<Value>> {
    let mut pedidos: Vec<Pedido> = Vec::new();
    for c in datos["codigos"].as_array().into_iter().flatten() {
        if let Some(p) = leer_pedido(db, &texto(c)).await? {
            pedidos.push(p);
        }
    }
    let mut usados: HashSet<usize> = HashSet::new();
    let mut hecho = Vec::new();
    for o in r["ordenes"].as_array().into_iter().flatten() {
        let (orden, codigo, documento) = (
            texto(&o["orden"]),
            texto(&o["codigo"]),
            texto(&o["documento"]),
        );
        // Si dos pedidos del lote son del mismo cliente, primero el que aún no tiene guía.
        let elegido = pedidos
            .iter()
            .enumerate()
            .filter(|(i, p)| {
                !usados.contains(i)
                    && !documento.is_empty()
                    && p.destinatario.documento.trim() == documento
            })
            .min_by_key(|(_, p)| p.guia.is_some())
            .map(|(i, _)| i);
        let Some(i) = elegido else {
            hecho.push(
                json!({ "orden": orden, "nota": "Ningún pedido del lote tiene ese documento." }),
            );
            continue;
        };
        usados.insert(i);
        let p = pedidos[i].clone();
        let detalle = Some("registrado en Shalom Pro por el agente".to_string());
        match anotar_guia(
            db,
            p.clone(),
            &orden,
            &codigo,
            FuenteEvento::Sistema,
            detalle,
        )
        .await?
        {
            Ok(n) => hecho.push(json!({ "codigo": n.codigo, "guia": orden, "estado": n.estado })),
            Err(FalloGuia::Problemas(ps)) => {
                let m: Vec<String> = ps.into_iter().map(|x| x.mensaje).collect();
                hecho.push(json!({ "codigo": p.codigo, "orden": orden, "nota": m.join(" ") }));
            }
            Err(FalloGuia::Estado(e)) => {
                hecho.push(json!({ "codigo": p.codigo, "orden": orden, "nota": e }))
            }
        }
    }
    Ok(hecho)
}
