//! Servidor MCP mínimo en `/api/mcp` para usar shalom-kit desde una IA
//! (Claude Code, Claude Desktop con un puente MCP, u otro cliente MCP por HTTP).
//!
//! Transporte: "Streamable HTTP" sin streaming. El cliente manda JSON-RPC 2.0 por
//! POST y recibe la respuesta en JSON. Usa el mismo `Authorization: Bearer <API_TOKEN>`
//! que el resto de la API.
//!
//! Para agregar una herramienta: súmala en `herramientas()` y atiéndela en `llamar()`.
//! Ninguna herramienta envía mensajes ni paga nada: el WhatsApp sale como enlace
//! para que la persona lo abra y decida.

use serde_json::{json, Value};
use shalom_core::{
    agencias, csv, mensajes, plazos, validar, EstadoEnvio, Evento, FuenteEvento, MedioPago, Pago,
    Reglas,
};
use worker::*;

use crate::{
    ahora, catalogo, extras, guardar_pedido, leer_pedido, listar_pedidos, recalcular_listo,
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
            match plazos::registrar_estado(&p, ev) {
                Ok(nuevo) => {
                    guardar_pedido(db, &nuevo).await?;
                    extras::avisar_cambio(db, p.estado, &nuevo).await;
                    texto(json!({ "codigo": nuevo.codigo, "estado": nuevo.estado }))
                }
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
        _ => fallo("Herramienta desconocida."),
    })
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
                "instructions": "Herramientas para tiendas que envían por Shalom (Perú). Revisa pedidos antes de subirlos a Shalom Pro, dice qué hacer hoy y arma mensajes de WhatsApp. Nunca pases la clave de recojo si el pedido tiene saldo por cobrar."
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
