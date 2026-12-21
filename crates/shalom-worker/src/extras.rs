//! Webhooks firmados, rótulo en PDF, ubigeo, tarifas de referencia y consulta de DNI.
//! Nada de esto entra a la cuenta de Shalom Pro de la tienda.

use serde::Deserialize;
use serde_json::{json, Value};
use shalom_core::{agencias, dni, rotulo, tarifas, webhooks, EstadoEnvio, Pedido, TipoPaquete};
use worker::wasm_bindgen::JsValue;
use worker::*;

use crate::{ahora, catalogo, error};

// ---------- ajustes ----------

pub async fn leer_ajuste(db: &D1Database, clave: &str) -> Result<Option<Value>> {
    #[derive(Deserialize)]
    struct Fila {
        valor: String,
    }
    let f: Option<Fila> = db
        .prepare("SELECT valor FROM ajustes WHERE clave = ?1")
        .bind(&[clave.into()])?
        .first(None)
        .await?;
    Ok(f.and_then(|f| serde_json::from_str(&f.valor).ok()))
}

pub async fn guardar_ajuste(db: &D1Database, clave: &str, valor: &Value) -> Result<()> {
    db.prepare("INSERT INTO ajustes (clave, valor) VALUES (?1, ?2) ON CONFLICT(clave) DO UPDATE SET valor = excluded.valor")
        .bind(&[clave.into(), valor.to_string().into()])?
        .run()
        .await?;
    Ok(())
}

// ---------- webhooks ----------

fn secreto_nuevo() -> String {
    let mut b = [0u8; 32];
    getrandom::getrandom(&mut b).expect("crypto.getRandomValues disponible");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Manda un aviso firmado al webhook configurado y lo anota. Si no hay webhook, no hace nada.
pub async fn enviar(db: &D1Database, evento: &Value) -> Result<Option<u16>> {
    let Some(conf) = leer_ajuste(db, "webhook").await? else {
        return Ok(None);
    };
    let (Some(url), Some(secreto)) = (conf["url"].as_str(), conf["secreto"].as_str()) else {
        return Ok(None);
    };
    let cuerpo = evento.to_string();
    let t = (Date::now().as_millis() / 1000) as i64;
    let cabeceras = Headers::new();
    cabeceras.set("content-type", "application/json")?;
    cabeceras.set(
        "x-shalom-kit-signature",
        &webhooks::cabecera_firma(secreto, t, &cuerpo),
    )?;
    cabeceras.set("user-agent", "shalom-kit-webhook")?;
    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_headers(cabeceras)
        .with_body(Some(cuerpo.into()));
    let (codigo, fallo) = match Request::new_with_init(url, &init) {
        Ok(r) => match Fetch::Request(r).send().await {
            Ok(resp) => (Some(resp.status_code()), None),
            Err(e) => (None, Some(e.to_string())),
        },
        Err(e) => (None, Some(e.to_string())),
    };
    db.prepare("INSERT INTO entregas_webhook (id_evento, fecha, url, estado_http, error) VALUES (?1, ?2, ?3, ?4, ?5)")
        .bind(&[
            evento["id_evento"].as_str().unwrap_or("").into(),
            ahora().into(),
            url.into(),
            codigo
                .map(|c| JsValue::from(c as f64))
                .unwrap_or(JsValue::NULL),
            fallo.map(JsValue::from).unwrap_or(JsValue::NULL),
        ])?
        .run()
        .await?;
    // Guarda solo las últimas 500 entregas.
    db.prepare("DELETE FROM entregas_webhook WHERE id NOT IN (SELECT id FROM entregas_webhook ORDER BY id DESC LIMIT 500)")
        .run()
        .await?;
    Ok(codigo)
}

/// Avisa si el estado cambió. Errores del webhook no rompen la operación principal.
pub async fn avisar_cambio(db: &D1Database, antes: EstadoEnvio, p: &Pedido) {
    if antes == p.estado {
        return;
    }
    let evento = webhooks::evento_estado(antes, p, &ahora());
    if let Err(e) = enviar(db, &evento).await {
        console_error!("No pude avisar al webhook: {e}");
    }
}

pub async fn put_webhook(mut req: Request, db: D1Database) -> Result<Response> {
    #[derive(Deserialize)]
    struct Cuerpo {
        url: String,
    }
    let Ok(c) = req.json::<Cuerpo>().await else {
        return error("Manda {\"url\": \"https://...\"}.", 400);
    };
    let url = c.url.trim();
    if !url.starts_with("https://") || Url::parse(url).is_err() {
        return error("La URL del webhook debe empezar con https://.", 400);
    }
    let secreto = secreto_nuevo();
    guardar_ajuste(&db, "webhook", &json!({ "url": url, "secreto": secreto })).await?;
    Response::from_json(&json!({
        "url": url,
        "secreto": secreto,
        "nota": "Guarda el secreto: no se vuelve a mostrar. Comprueba la cabecera X-Shalom-Kit-Signature (t=...,v1=HMAC-SHA256 de t.cuerpo)."
    }))
}

pub async fn get_webhook(db: D1Database) -> Result<Response> {
    match leer_ajuste(&db, "webhook").await? {
        Some(c) => Response::from_json(&json!({ "configurado": true, "url": c["url"] })),
        None => Response::from_json(&json!({ "configurado": false })),
    }
}

pub async fn delete_webhook(db: D1Database) -> Result<Response> {
    db.prepare("DELETE FROM ajustes WHERE clave = 'webhook'")
        .run()
        .await?;
    Response::from_json(&json!({ "configurado": false }))
}

pub async fn entregas(db: D1Database) -> Result<Response> {
    let r = db
        .prepare("SELECT id_evento, fecha, url, estado_http, error FROM entregas_webhook ORDER BY id DESC LIMIT 50")
        .all()
        .await?;
    Response::from_json(&r.results::<Value>()?)
}

pub async fn probar_webhook(db: D1Database) -> Result<Response> {
    let evento = json!({
        "evento": "prueba",
        "id_evento": format!("prueba:{}", Date::now().as_millis()),
        "fecha": ahora(),
        "datos": { "mensaje": "Aviso de prueba de shalom-kit" }
    });
    match enviar(&db, &evento).await? {
        Some(c) => Response::from_json(&json!({ "enviado": true, "estado_http": c })),
        None => error(
            "No hay webhook configurado o no respondió. Mira /api/webhooks/entregas.",
            409,
        ),
    }
}

// ---------- rótulo ----------

pub async fn rotulo_pdf(req: Request, db: D1Database, p: Pedido) -> Result<Response> {
    let cat = catalogo(&db).await?;
    let agencia = p
        .agencia_destino_id
        .as_deref()
        .and_then(|id| cat.iter().find(|a| a.id == id));
    let url = req.url()?;
    let origen = url
        .query_pairs()
        .find(|(k, _)| k == "origen")
        .map(|(_, v)| v.to_string());
    let bytes = rotulo::rotulo_pdf(&p, agencia, origen.as_deref());
    let mut r = Response::from_bytes(bytes)?;
    r.headers_mut().set("content-type", "application/pdf")?;
    r.headers_mut().set(
        "content-disposition",
        &format!(
            "inline; filename=\"rotulo-{}.pdf\"",
            p.codigo.replace('"', "")
        ),
    )?;
    Ok(r)
}

// ---------- ubigeo y filtro por lugar ----------

pub async fn ubigeo(db: D1Database) -> Result<Response> {
    Response::from_json(&agencias::ubigeo(&catalogo(&db).await?))
}

pub fn filtrar_por_lugar(cat: &[shalom_core::Agencia], url: &Url) -> Option<Result<Response>> {
    let q = |k: &str| {
        url.query_pairs()
            .find(|(c, _)| c == k)
            .map(|(_, v)| v.to_string())
            .unwrap_or_default()
    };
    let (d, p, di) = (q("departamento"), q("provincia"), q("distrito"));
    if d.is_empty() && p.is_empty() && di.is_empty() {
        return None;
    }
    Some(Response::from_json(&agencias::agencias_en(
        cat, &d, &p, &di,
    )))
}

// ---------- tarifas ----------

pub async fn put_tarifas(mut req: Request, db: D1Database) -> Result<Response> {
    let Ok(t) = req.json::<tarifas::TablaTarifas>().await else {
        return error(
            "Manda la tabla de tarifas en JSON (mira datos/tarifas.ejemplo.json).",
            400,
        );
    };
    guardar_ajuste(&db, "tarifas", &serde_json::to_value(&t)?).await?;
    Response::from_json(&json!({ "filas": t.filas.len(), "ejemplo": t.ejemplo }))
}

pub async fn get_tarifas(db: D1Database) -> Result<Response> {
    Response::from_json(&leer_ajuste(&db, "tarifas").await?.unwrap_or(json!(null)))
}

pub async fn cotizar_en(
    db: &D1Database,
    paquete: &str,
    origen: &str,
    destino: &str,
) -> Result<std::result::Result<Value, String>> {
    let Some(tabla) = leer_ajuste(db, "tarifas").await? else {
        return Ok(Err(
            "Todavía no cargas tu tabla de tarifas (PUT /api/tarifas).".into(),
        ));
    };
    let tabla: tarifas::TablaTarifas = serde_json::from_value(tabla)?;
    let Some(paquete) = TipoPaquete::desde_texto(paquete) else {
        return Ok(Err(format!("Paquete \"{paquete}\" desconocido.")));
    };
    let cat = catalogo(db).await?;
    let buscar = |id: &str| cat.iter().find(|a| a.id == id).cloned();
    let (Some(o), Some(d)) = (buscar(origen), buscar(destino)) else {
        return Ok(Err(
            "No encontré la agencia de origen o de destino en tu catálogo.".into(),
        ));
    };
    Ok(Ok(serde_json::to_value(tarifas::cotizar(
        &tabla, paquete, &o, &d,
    ))?))
}

pub async fn cotizar(req: Request, db: D1Database) -> Result<Response> {
    let url = req.url()?;
    let q = |k: &str| {
        url.query_pairs()
            .find(|(c, _)| c == k)
            .map(|(_, v)| v.to_string())
            .unwrap_or_default()
    };
    match cotizar_en(&db, &q("paquete"), &q("origen"), &q("destino")).await? {
        Ok(v) => Response::from_json(&v),
        Err(m) => error(&m, 400),
    }
}

// ---------- DNI con token propio ----------

/// Consulta un DNI en el servicio que configuró quien despliega.
/// `DNI_API_URL` (variable) con `{dni}` donde va el número, y `DNI_TOKEN` (secreto).
pub async fn consultar_dni(env: &Env, numero: &str) -> std::result::Result<Value, (String, u16)> {
    if !(numero.len() == 8 && numero.bytes().all(|b| b.is_ascii_digit())) {
        return Err(("El DNI tiene 8 dígitos.".into(), 400));
    }
    let plantilla = env
        .var("DNI_API_URL")
        .map(|v| v.to_string())
        .unwrap_or_default();
    let token = env
        .secret("DNI_TOKEN")
        .map(|v| v.to_string())
        .unwrap_or_default();
    if plantilla.is_empty() || token.is_empty() {
        return Err((
            "La consulta de DNI no está configurada. Pon DNI_API_URL y el secreto DNI_TOKEN (ver README del worker).".into(),
            501,
        ));
    }
    let url = plantilla.replace("{dni}", numero);
    let cabeceras = Headers::new();
    let _ = cabeceras.set("authorization", &format!("Bearer {token}"));
    let _ = cabeceras.set("accept", "application/json");
    let mut init = RequestInit::new();
    init.with_method(Method::Get).with_headers(cabeceras);
    let req = Request::new_with_init(&url, &init).map_err(|e| (e.to_string(), 502))?;
    let mut resp = Fetch::Request(req)
        .send()
        .await
        .map_err(|e| (e.to_string(), 502))?;
    let v: Value = resp
        .json()
        .await
        .map_err(|_| ("El servicio de DNI no devolvió JSON.".to_string(), 502))?;
    match dni::nombre_desde_respuesta(&v) {
        Some(nombre) => Ok(json!({ "dni": numero, "nombre": nombre })),
        None => Err(("El servicio de DNI no encontró ese número.".into(), 404)),
    }
}

pub async fn dni_http(env: &Env, numero: &str) -> Result<Response> {
    match consultar_dni(env, numero).await {
        Ok(v) => Response::from_json(&v),
        Err((m, c)) => error(&m, c),
    }
}
