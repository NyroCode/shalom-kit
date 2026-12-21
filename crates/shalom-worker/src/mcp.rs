//! Servidor MCP mínimo en `/api/mcp` para usar shalom-kit desde una IA
//! (Claude Code, Claude Desktop con un puente MCP, u otro cliente MCP por HTTP).
//!
//! Transporte: "Streamable HTTP" sin streaming. El cliente manda JSON-RPC 2.0 por
//! POST y recibe la respuesta en JSON. Usa el mismo `Authorization: Bearer <API_TOKEN>`
//! que el resto de la API.
//!
//! Para agregar una herramienta: súmala en `herramientas()` y atiéndela en `llamar()`.
//! Ninguna herramienta envía mensajes ni paga nada: el WhatsApp sale como enlace
//! para que la persona lo abra y decida. Las que necesitan Chrome (rastrear_guia,
//! cotizar_shalom, shalom_pro) dejan un trabajo al agente de la tienda (`trabajos.rs`);
//! registrar envíos en Shalom Pro solo pasa si el agente se inició con --permitir-registrar.

use serde_json::{json, Value};
use shalom_core::{
    agencias, csv, mensajes, plazos, validar, EstadoEnvio, Evento, FuenteEvento, MedioPago, Pago,
    Reglas,
};
use worker::*;

use crate::{
    ahora, anotar_estado, catalogo, extras, guardar_pedido, leer_pedido, listar_pedidos,
    recalcular_listo, trabajos,
};

pub const VERSION_PROTOCOLO: &str = "2025-06-18";

fn herramientas() -> Value {
    let obj = |props: Value, req: &[&str]| json!({ "type": "object", "properties": props, "required": req });
    json!([
        {
            "name": "revisar_pedidos",
            "description": "Lista los pedidos guardados con lo que le falta a cada uno (DNI, celular, agencia, clave, repetidos) y cuántos están listos para Shalom Pro.",
            "inputSchema": obj(json!({ "estado": { "type": "string", "description": "Opcional: borrador, listo, guia_creada, en_transito, en_destino, entregado." } }), &[])
        },
        {
            "name": "ver_pedido",
            "description": "Muestra un pedido por su código: datos, estado, saldo por cobrar y problemas.",
            "inputSchema": obj(json!({ "codigo": { "type": "string" } }), &["codigo"])
        },
        {
            "name": "agregar_pedidos",
            "description": "Agrega pedidos desde texto CSV (encabezados como codigo;documento;nombre;celular;agencia;paquete;clave;total;adelanto;detalle). No sobrescribe códigos que ya existen.",
            "inputSchema": obj(json!({ "csv": { "type": "string" } }), &["csv"])
        },
        {
            "name": "pendientes_de_hoy",
            "description": "Lo que hay que hacer hoy: dejar paquetes, avisar llegadas, cobrar saldos, recoger antes de que cobren almacén.",
            "inputSchema": obj(json!({}), &[])
        },
        {
            "name": "mensaje_whatsapp",
            "description": "Arma el mensaje de WhatsApp para un pedido según su estado y devuelve el texto y un enlace wa.me. No lo envía. Si hay saldo, nunca incluye la clave.",
            "inputSchema": obj(json!({ "codigo": { "type": "string" } }), &["codigo"])
        },
        {
            "name": "buscar_agencia",
            "description": "Busca la agencia de Shalom por lo que escribió el cliente (por ejemplo \"shalom de zamácola\").",
            "inputSchema": obj(json!({ "texto": { "type": "string" } }), &["texto"])
        },
        {
            "name": "agencias_en_lugar",
            "description": "Lista las agencias que reciben envíos en un departamento, provincia o distrito. Sin datos, devuelve los lugares que hay en el catálogo.",
            "inputSchema": obj(json!({ "departamento": { "type": "string" }, "provincia": { "type": "string" }, "distrito": { "type": "string" } }), &[])
        },
        {
            "name": "cotizar",
            "description": "Precio de referencia de un envío según la tabla de tarifas de la tienda (no es el precio de Shalom). Usa ids de agencia del catálogo.",
            "inputSchema": obj(json!({ "paquete": { "type": "string", "description": "SOBRE, PAQUETE XXS, XS, S, M o L" }, "origen": { "type": "string" }, "destino": { "type": "string" } }), &["paquete", "origen", "destino"])
        },
        {
            "name": "consultar_dni",
            "description": "Nombre de una persona por su DNI, con el servicio y token que configuró la tienda. Si no está configurado, lo dice.",
            "inputSchema": obj(json!({ "dni": { "type": "string" } }), &["dni"])
        },
        {
            "name": "rotulo",
            "description": "Dirección del rótulo en PDF de un pedido (sin la clave de recojo). Se descarga con el mismo token.",
            "inputSchema": obj(json!({ "codigo": { "type": "string" } }), &["codigo"])
        },
        {
            "name": "cambiar_estado",
            "description": "Anota el nuevo estado de un envío (en_transito, en_destino, entregado, retorno, anulado).",
            "inputSchema": obj(json!({ "codigo": { "type": "string" }, "estado": { "type": "string" } }), &["codigo", "estado"])
        },
        {
            "name": "agente_conectado",
            "description": "Dice si el agente de shalom-kit (Chrome en la PC de la tienda) está conectado, si tiene abierta la sesión de Shalom Pro y cuántos trabajos esperan.",
            "inputSchema": obj(json!({}), &[])
        },
        {
            "name": "rastrear_guia",
            "description": "Rastrea una guía en la página pública de Shalom y, si es de un pedido, anota el estado nuevo. Necesita el agente corriendo en la PC de la tienda.",
            "inputSchema": obj(json!({ "numero": { "type": "string", "description": "N° de orden del ticket (8 a 12 dígitos)" }, "codigo": { "type": "string", "description": "Código del ticket (4 caracteres)" } }), &["numero", "codigo"])
        },
        {
            "name": "cotizar_shalom",
            "description": "Precio real de Shalom entre dos lugares (lo lee de su página). Necesita el agente corriendo en la PC de la tienda.",
            "inputSchema": obj(json!({ "origen": { "type": "string", "description": "Por ejemplo, Arequipa" }, "destino": { "type": "string", "description": "Por ejemplo, Lima" }, "aereo": { "type": "boolean" } }), &["origen", "destino"])
        },
        {
            "name": "shalom_pro",
            "description": "Usa la sesión de Shalom Pro que una persona abrió en la PC de la tienda (necesita el agente corriendo con --pro). pendientes, historial, comprobantes, rotulo (orden), cambiar_clave (orden, clave) o subir_lote (codigos): sube los pedidos y solo registra los envíos (cuesta dinero) si el agente se inició con --permitir-registrar y registrar es true; si no, los deja en la revisión de Shalom Pro para que una persona los confirme.",
            "inputSchema": obj(json!({
                "accion": { "type": "string", "enum": ["pendientes", "historial", "comprobantes", "rotulo", "subir_lote", "cambiar_clave"] },
                "orden": { "type": "string", "description": "N° de orden (rotulo, cambiar_clave)" },
                "clave": { "type": "string", "description": "Clave de recojo nueva de 4 dígitos (cambiar_clave)" },
                "codigos": { "type": "array", "items": { "type": "string" }, "description": "Códigos de pedido, hasta 50 (subir_lote)" },
                "registrar": { "type": "boolean", "description": "subir_lote: pedir que registre los envíos (cuesta dinero)" }
            }), &["accion"])
        },
        {
            "name": "anotar_pago",
            "description": "Anota un pago que el cliente ya hizo (por ejemplo un yapeo del saldo).",
            "inputSchema": obj(json!({ "codigo": { "type": "string" }, "monto": { "type": "number" }, "medio": { "type": "string", "description": "yape, plin, transferencia, efectivo u otro" } }), &["codigo", "monto"])
        }
    ])
}

fn texto(v: Value) -> Value {
    json!({ "content": [{ "type": "text", "text": v.to_string() }], "structuredContent": v })
}

fn fallo(m: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": m }], "isError": true })
}

fn arg<'a>(a: &'a Value, k: &str) -> &'a str {
    a.get(k).and_then(Value::as_str).unwrap_or("").trim()
}

async fn llamar(db: &D1Database, env: &Env, nombre: &str, a: &Value) -> Result<Value> {
    Ok(match nombre {
        "revisar_pedidos" => {
            let estado = Some(arg(a, "estado")).filter(|s| !s.is_empty());
            let ps = listar_pedidos(db, estado).await?;
            let cat = catalogo(db).await?;
            let problemas = validar::revisar_pedidos(&ps, &cat);
            texto(json!({
                "total": ps.len(),
                "listos": ps.len() - problemas.len(),
                "con_problemas": problemas,
            }))
        }
        "ver_pedido" => match leer_pedido(db, arg(a, "codigo")).await? {
            Some(p) => texto(json!({
                "pedido": p,
                "saldo_por_cobrar": plazos::saldo_pendiente(&p),
                "problemas": validar::validar_pedido(&p),
            })),
            None => fallo("No existe ese pedido."),
        },
        "agregar_pedidos" => {
            let filas = match csv::leer_csv(arg(a, "csv")) {
                Ok(f) => f,
                Err(e) => return Ok(fallo(&e)),
            };
            let imp = csv::pedidos_desde_filas(&filas, &ahora());
            let mut avisos: Vec<Value> = imp.errores.iter().map(|e| json!(e)).collect();
            let mut agregados = 0;
            for p in imp.pedidos {
                if leer_pedido(db, &p.codigo).await?.is_some() {
                    avisos.push(json!({ "campo": "codigo", "mensaje": format!("{} ya existe: no se sobrescribe.", p.codigo) }));
                    continue;
                }
                guardar_pedido(db, &recalcular_listo(p)).await?;
                agregados += 1;
            }
            texto(json!({ "agregados": agregados, "avisos": avisos }))
        }
        "pendientes_de_hoy" => {
            let ps = listar_pedidos(db, None).await?;
            let hoy = plazos::parsear_fecha(&ahora()).expect("fecha propia válida");
            texto(json!(plazos::alertas_del_dia(&ps, hoy, &Reglas::default())))
        }
        "mensaje_whatsapp" => {
            let Some(p) = leer_pedido(db, arg(a, "codigo")).await? else {
                return Ok(fallo("No existe ese pedido."));
            };
            let Some(tipo) = mensajes::mensaje_para_estado(&p) else {
                return Ok(fallo("Este pedido todavía no tiene un mensaje que mandar."));
            };
            let cat = catalogo(db).await?;
            let agencia = p
                .agencia_destino_id
                .as_deref()
                .and_then(|id| cat.iter().find(|x| x.id == id));
            texto(json!(mensajes::armar_mensaje(
                &p,
                tipo,
                agencia,
                &Reglas::default(),
                None
            )))
        }
        "buscar_agencia" => {
            let cat = catalogo(db).await?;
            texto(json!(agencias::buscar_agencias(&cat, arg(a, "texto"), 5)))
        }
        "cambiar_estado" => {
            let Some(p) = leer_pedido(db, arg(a, "codigo")).await? else {
                return Ok(fallo("No existe ese pedido."));
            };
            let Ok(estado) = serde_json::from_value::<EstadoEnvio>(json!(arg(a, "estado"))) else {
                return Ok(fallo("Estado desconocido. Usa en_transito, en_destino, entregado, retorno o anulado."));
            };
            let ev = Evento {
                estado,
                fecha: ahora(),
                fuente: FuenteEvento::Manual,
                detalle: Some("anotado desde una IA".into()),
            };
            match anotar_estado(db, &p, ev).await? {
                Ok(nuevo) => texto(json!({ "codigo": nuevo.codigo, "estado": nuevo.estado })),
                Err(e) => fallo(&e),
            }
        }
        "anotar_pago" => {
            let Some(mut p) = leer_pedido(db, arg(a, "codigo")).await? else {
                return Ok(fallo("No existe ese pedido."));
            };
            let monto = a.get("monto").and_then(Value::as_f64).unwrap_or(0.0);
            if monto.is_nan() || monto <= 0.0 {
                return Ok(fallo("El monto debe ser mayor que 0."));
            }
            let medio = serde_json::from_value::<MedioPago>(json!(arg(a, "medio")))
                .unwrap_or(MedioPago::Otro);
            p.pagos.push(Pago {
                monto,
                fecha: ahora(),
                medio,
                referencia: Some("anotado desde una IA".into()),
            });
            guardar_pedido(db, &p).await?;
            texto(json!({ "codigo": p.codigo, "saldo_por_cobrar": plazos::saldo_pendiente(&p) }))
        }
        "agencias_en_lugar" => {
            let cat = catalogo(db).await?;
            let (d, p, di) = (
                arg(a, "departamento"),
                arg(a, "provincia"),
                arg(a, "distrito"),
            );
            if d.is_empty() && p.is_empty() && di.is_empty() {
                texto(json!(agencias::ubigeo(&cat)))
            } else {
                texto(json!(agencias::agencias_en(&cat, d, p, di)))
            }
        }
        "cotizar" => {
            match extras::cotizar_en(db, arg(a, "paquete"), arg(a, "origen"), arg(a, "destino"))
                .await?
            {
                Ok(v) => texto(v),
                Err(m) => fallo(&m),
            }
        }
        "consultar_dni" => match extras::consultar_dni(env, arg(a, "dni")).await {
            Ok(v) => texto(v),
            Err((m, _)) => fallo(&m),
        },
        "rotulo" => match leer_pedido(db, arg(a, "codigo")).await? {
            Some(p) => texto(
                json!({ "ruta": format!("/api/pedidos/{}/rotulo", p.codigo), "nota": "Ábrelo con la misma cabecera de token. Agrega ?origen=<tu agencia> si quieres que salga." }),
            ),
            None => fallo("No existe ese pedido."),
        },
        "agente_conectado" => texto(trabajos::agente(db).await?),
        "rastrear_guia" => {
            let datos = json!({ "numero": arg(a, "numero"), "codigo": arg(a, "codigo") });
            trabajo(db, "rastrear", datos).await?
        }
        "cotizar_shalom" => {
            let datos = json!({ "origen": arg(a, "origen"), "destino": arg(a, "destino"), "aereo": a.get("aereo").cloned().unwrap_or(Value::Null) });
            trabajo(db, "cotizar_shalom", datos).await?
        }
        "shalom_pro" => {
            let (tipo, datos) = match arg(a, "accion") {
                "pendientes" => ("pro_pendientes", json!({})),
                "historial" => ("pro_historial", json!({})),
                "comprobantes" => ("pro_comprobantes", json!({})),
                "rotulo" => ("pro_rotulo", json!({ "orden": arg(a, "orden") })),
                "cambiar_clave" => ("pro_cambiar_clave", json!({ "orden": arg(a, "orden"), "clave": arg(a, "clave") })),
                "subir_lote" => ("pro_subir_lote", json!({ "codigos": a.get("codigos").cloned().unwrap_or(json!([])), "registrar": a.get("registrar").cloned().unwrap_or(json!(false)) })),
                _ => return Ok(fallo("Acción desconocida. Usa pendientes, historial, comprobantes, rotulo, subir_lote o cambiar_clave.")),
            };
            trabajo(db, tipo, datos).await?
        }
        _ => fallo("Herramienta desconocida."),
    })
}

/// Crea un trabajo para el agente y espera su resultado hasta 25 segundos, como `POST /api/trabajos`.
async fn trabajo(db: &D1Database, tipo: &str, datos: Value) -> Result<Value> {
    let mut v = match trabajos::crear_y_esperar(db, tipo, datos, trabajos::ESPERA_MAX).await? {
        Ok(v) => v,
        Err(e) => return Ok(fallo(&e)),
    };
    // El PDF del rótulo no va en el texto: es largo y no le sirve a la IA.
    let pdf = v
        .pointer("/resultado/pdf_base64")
        .and_then(Value::as_str)
        .map(bytes_base64);
    if let (Some(n), Some(r)) = (pdf, v.get_mut("resultado").and_then(Value::as_object_mut)) {
        r.remove("pdf_base64");
        r.insert("pdf_bytes".into(), json!(n));
        let id = v["id"].as_str().unwrap_or_default();
        v["nota"] = json!(format!("El PDF ({n} bytes) está en GET /api/trabajos/{id}, campo resultado.pdf_base64, con el mismo token."));
    }
    if !matches!(v["estado"].as_str(), Some("listo" | "error")) {
        let id = v["id"].as_str().unwrap_or_default();
        v["nota"] = json!(format!("El agente aún no respondió. Consulta GET /api/trabajos/{id} en un rato. Si sigue pendiente, revisa que shalom-kit agente esté abierto en la PC de la tienda."));
    }
    Ok(texto(v))
}

/// Bytes que ocupa un texto en base64 ya decodificado.
fn bytes_base64(b64: &str) -> usize {
    let limpio = b64.trim();
    let relleno = limpio.bytes().rev().take_while(|&b| b == b'=').count();
    (limpio.len() / 4 * 3).saturating_sub(relleno)
}

fn respuesta(id: Value, resultado: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": resultado })
}

fn error_rpc(id: Value, codigo: i64, mensaje: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": codigo, "message": mensaje } })
}

/// Atiende un mensaje JSON-RPC. `None` = era una notificación (no lleva respuesta).
pub async fn atender(db: &D1Database, env: &Env, m: &Value) -> Result<Option<Value>> {
    let Some(id) = m.get("id").cloned() else {
        return Ok(None);
    };
    let metodo = m.get("method").and_then(Value::as_str).unwrap_or("");
    let params = m.get("params").cloned().unwrap_or(json!({}));
    Ok(Some(match metodo {
        "initialize" => respuesta(
            id,
            json!({
                "protocolVersion": VERSION_PROTOCOLO,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "shalom-kit", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "Herramientas para tiendas que envían por Shalom (Perú). Revisa pedidos antes de subirlos a Shalom Pro, dice qué hacer hoy y arma mensajes de WhatsApp. rastrear_guia, cotizar_shalom y shalom_pro necesitan el agente abierto en la PC de la tienda: revisa antes agente_conectado. Nunca pases la clave de recojo si el pedido tiene saldo por cobrar."
            }),
        ),
        "ping" => respuesta(id, json!({})),
        "tools/list" => respuesta(id, json!({ "tools": herramientas() })),
        "tools/call" => {
            let nombre = params.get("name").and_then(Value::as_str).unwrap_or("");
            let a = params.get("arguments").cloned().unwrap_or(json!({}));
            respuesta(id, llamar(db, env, nombre, &a).await?)
        }
        _ => error_rpc(id, -32601, "Método no soportado."),
    }))
}

/// POST /api/mcp: un mensaje o una lista de mensajes JSON-RPC.
pub async fn post(mut req: Request, db: D1Database, env: &Env) -> Result<Response> {
    let Ok(cuerpo) = req.json::<Value>().await else {
        return Ok(
            Response::from_json(&error_rpc(Value::Null, -32700, "JSON inválido."))?
                .with_status(400),
        );
    };
    let mut salida = Vec::new();
    let lista = match &cuerpo {
        Value::Array(v) => v.clone(),
        otro => vec![otro.clone()],
    };
    for m in &lista {
        if let Some(r) = atender(&db, env, m).await? {
            salida.push(r);
        }
    }
    if salida.is_empty() {
        return Ok(Response::empty()?.with_status(202));
    }
    let cuerpo = if cuerpo.is_array() {
        Value::Array(salida)
    } else {
        salida.remove(0)
    };
    let mut r = Response::from_json(&cuerpo)?;
    r.headers_mut()
        .set("mcp-protocol-version", VERSION_PROTOCOLO)?;
    Ok(r)
}
