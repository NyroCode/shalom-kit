//! Puente entre el asistente web (JavaScript) y el núcleo en Rust.
//!
//! Todo entra y sale como JSON (texto) o bytes, para que el lado JavaScript sea
//! simple y no dependa de tipos generados. Los errores vuelven como
//! `{"error": "mensaje"}`. Nada de esto usa la red: corre en el navegador.

use serde::Serialize;
use serde_json::{json, Value};
use shalom_core::{
    agencias, cobros, csv, lotes, mensajes, plazos, rotulo, tarifas, validar, Agencia, Pedido,
    Reglas, TipoPaquete,
};
use wasm_bindgen::prelude::*;

fn a_json<T: Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_else(|e| json!({ "error": e.to_string() }).to_string())
}

fn error(m: impl std::fmt::Display) -> String {
    json!({ "error": m.to_string() }).to_string()
}

fn leer<T: serde::de::DeserializeOwned>(texto: &str, que: &str) -> Result<T, String> {
    serde_json::from_str(texto).map_err(|e| format!("No pude leer {que}: {e}"))
}

fn reglas(texto: &str) -> Reglas {
    serde_json::from_str(texto).unwrap_or_default()
}

/// Versión del kit, para mostrarla en la interfaz.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Lee un catálogo de agencias (JSON o CSV) y lo devuelve normalizado.
#[wasm_bindgen]
pub fn leer_catalogo(texto: &str) -> String {
    match agencias::catalogo_desde_texto(texto) {
        Ok(c) => a_json(&c),
        Err(e) => error(e),
    }
}

/// Lee la hoja de pedidos (xlsx, xls, ods o csv) y la convierte en pedidos.
/// A los que no tienen agencia pero sí texto, les sugiere hasta 3 agencias.
/// Devuelve `{pedidos, errores, avisos, sugerencias: {codigo: [agencias]}}`.
#[wasm_bindgen]
pub fn importar_pedidos(
    bytes: &[u8],
    nombre_archivo: &str,
    catalogo_json: &str,
    ahora: &str,
) -> String {
    let catalogo: Vec<Agencia> = serde_json::from_str(catalogo_json).unwrap_or_default();
    let hoja = match shalom_excel::leer_hoja(bytes, nombre_archivo) {
        Ok(h) => h,
        Err(e) => return error(e),
    };
    let mut imp = csv::pedidos_desde_filas(&hoja.filas, ahora);
    let mut sugerencias = serde_json::Map::new();
    for p in &mut imp.pedidos {
        // Si la hoja trae el nombre exacto de una agencia en vez del id, lo resolvemos.
        if p.agencia_destino_id.is_none() {
            if let Some(t) = &p.agencia_destino_texto {
                let s = agencias::buscar_agencias(&catalogo, t, 3);
                if let Some(primera) = s
                    .first()
                    .filter(|x| x.puntaje >= 1.0 && s.get(1).is_none_or(|y| y.puntaje < x.puntaje))
                {
                    p.agencia_destino_id = Some(primera.agencia.id.clone());
                }
                sugerencias.insert(
                    p.codigo.clone(),
                    serde_json::to_value(&s).unwrap_or(Value::Null),
                );
            }
        }
        if validar::validar_pedido(p).is_empty() {
            p.estado = shalom_core::EstadoEnvio::Listo;
        }
    }
    json!({ "pedidos": imp.pedidos, "errores": imp.errores, "avisos": hoja.avisos, "sugerencias": sugerencias }).to_string()
}

/// Problemas de cada pedido: `{codigo: [problemas]}` (solo los que tienen alguno).
/// Con el catálogo también dice si la agencia no recibe envíos y señala pedidos repetidos.
#[wasm_bindgen]
pub fn validar_pedidos(pedidos_json: &str, catalogo_json: &str) -> String {
    let pedidos: Vec<Pedido> = match leer(pedidos_json, "los pedidos") {
        Ok(p) => p,
        Err(e) => return error(e),
    };
    let catalogo: Vec<Agencia> = if catalogo_json.trim().is_empty() {
        Vec::new()
    } else {
        match leer(catalogo_json, "el catálogo") {
            Ok(c) => c,
            Err(e) => return error(e),
        }
    };
    a_json(&validar::revisar_pedidos(&pedidos, &catalogo))
}

#[wasm_bindgen]
pub fn sugerir_clave(documento: &str) -> String {
    validar::sugerir_clave(documento)
}

#[wasm_bindgen]
pub fn buscar_agencias(catalogo_json: &str, texto: &str, max: usize) -> String {
    match leer::<Vec<Agencia>>(catalogo_json, "el catálogo") {
        Ok(c) => a_json(&agencias::buscar_agencias(&c, texto, max)),
        Err(e) => error(e),
    }
}

#[wasm_bindgen]
pub fn agencias_cercanas(catalogo_json: &str, lat: f64, lng: f64, max: usize) -> String {
    match leer::<Vec<Agencia>>(catalogo_json, "el catálogo") {
        Ok(c) => a_json(&agencias::agencias_cercanas(&c, lat, lng, max)),
        Err(e) => error(e),
    }
}

/// Devuelve el lote con solo los códigos por archivo (los pedidos ya los tiene la interfaz).
#[wasm_bindgen]
pub fn armar_lote(pedidos_json: &str, reglas_json: &str) -> String {
    let pedidos: Vec<Pedido> = match leer(pedidos_json, "los pedidos") {
        Ok(p) => p,
        Err(e) => return error(e),
    };
    let l = lotes::armar_lote(&pedidos, &reglas(reglas_json));
    json!({
        "archivos": l.archivos.iter().map(|a| a.iter().map(|p| p.codigo.clone()).collect::<Vec<_>>()).collect::<Vec<_>>(),
        "apartados": l.apartados.iter().map(|a| json!({"codigo": a.pedido.codigo, "problemas": a.problemas})).collect::<Vec<_>>(),
        "duplicados": l.duplicados,
        "omitidos": l.omitidos,
    })
    .to_string()
}

/// Llena la plantilla oficial con los pedidos dados. Devuelve los bytes del .xlsx,
/// o un arreglo vacío si falla (el detalle queda en `ultimo_resultado()`).
#[wasm_bindgen]
pub fn rellenar_plantilla(
    plantilla: &[u8],
    pedidos_json: &str,
    catalogo_json: &str,
    origen: &str,
) -> Vec<u8> {
    let r = (|| -> Result<(Vec<u8>, String), String> {
        let pedidos: Vec<Pedido> = leer(pedidos_json, "los pedidos")?;
        let catalogo: Vec<Agencia> = serde_json::from_str(catalogo_json).unwrap_or_default();
        let opciones = shalom_excel::OpcionesRelleno {
            origen: (!origen.trim().is_empty()).then(|| origen.trim().to_string()),
            destino_como_id: false,
        };
        let (bytes, res) =
            shalom_excel::rellenar_plantilla(plantilla, &pedidos, &catalogo, &opciones)?;
        Ok((bytes, a_json(&res)))
    })();
    match r {
        Ok((bytes, res)) => {
            ULTIMO.with(|u| *u.borrow_mut() = res);
            bytes
        }
        Err(e) => {
            ULTIMO.with(|u| *u.borrow_mut() = error(e));
            Vec::new()
        }
    }
}

thread_local! {
    static ULTIMO: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// Resultado (o error) del último `rellenar_plantilla`.
#[wasm_bindgen]
pub fn ultimo_resultado() -> String {
    ULTIMO.with(|u| u.borrow().clone())
}

/// Cambia el estado de un pedido. Devuelve el pedido nuevo o `{error}`.
#[wasm_bindgen]
pub fn registrar_estado(pedido_json: &str, estado: &str, ahora: &str, detalle: &str) -> String {
    let r = (|| -> Result<Pedido, String> {
        let p: Pedido = leer(pedido_json, "el pedido")?;
        let estado = shalom_core::EstadoEnvio::desde_texto(estado)
            .ok_or(format!("Estado desconocido: {estado}"))?;
        let detalle = (!detalle.is_empty()).then(|| detalle.to_string());
        plazos::registrar_estado(
            &p,
            shalom_core::Evento {
                estado,
                fecha: ahora.into(),
                fuente: shalom_core::FuenteEvento::Manual,
                detalle,
            },
        )
    })();
    r.map(|p| a_json(&p)).unwrap_or_else(error)
}

/// Registra la guía (número y código del ticket) y pasa el pedido a "guia_creada".
#[wasm_bindgen]
pub fn registrar_guia(pedido_json: &str, numero: &str, codigo: &str, ahora: &str) -> String {
    let r = (|| -> Result<Pedido, String> {
        let mut p: Pedido = leer(pedido_json, "el pedido")?;
        let pr = validar::validar_numero_guia(numero.trim(), codigo.trim());
        if let Some(x) = pr.first() {
            return Err(x.mensaje.clone());
        }
        p.guia = Some(shalom_core::Guia {
            numero: numero.trim().into(),
            codigo: codigo.trim().to_uppercase(),
        });
        plazos::registrar_estado(
            &p,
            shalom_core::Evento {
                estado: shalom_core::EstadoEnvio::GuiaCreada,
                fecha: ahora.into(),
                fuente: shalom_core::FuenteEvento::Manual,
                detalle: None,
            },
        )
    })();
    r.map(|p| a_json(&p)).unwrap_or_else(error)
}

/// Mensaje de WhatsApp para el estado actual (o el tipo pedido).
#[wasm_bindgen]
pub fn armar_mensaje(
    pedido_json: &str,
    tipo: &str,
    catalogo_json: &str,
    reglas_json: &str,
) -> String {
    let r = (|| -> Result<mensajes::MensajeListo, String> {
        let p: Pedido = leer(pedido_json, "el pedido")?;
        let catalogo: Vec<Agencia> = serde_json::from_str(catalogo_json).unwrap_or_default();
        let tipo = if tipo.is_empty() {
            mensajes::mensaje_para_estado(&p).ok_or("No hay mensaje para este estado.")?
        } else {
            mensajes::TipoMensaje::desde_texto(tipo).ok_or("Tipo de mensaje desconocido.")?
        };
        let agencia = p
            .agencia_destino_id
            .as_deref()
            .and_then(|id| catalogo.iter().find(|a| a.id == id));
        Ok(mensajes::armar_mensaje(
            &p,
            tipo,
            agencia,
            &reglas(reglas_json),
            None,
        ))
    })();
    r.map(|m| a_json(&m)).unwrap_or_else(error)
}

/// Alertas del día para todos los pedidos.
#[wasm_bindgen]
pub fn alertas(pedidos_json: &str, ahora: &str, reglas_json: &str) -> String {
    let r = (|| -> Result<Vec<plazos::Alerta>, String> {
        let pedidos: Vec<Pedido> = leer(pedidos_json, "los pedidos")?;
        let ahora = plazos::parsear_fecha(ahora).ok_or("Fecha actual inválida.")?;
        Ok(plazos::alertas_del_dia(
            &pedidos,
            ahora,
            &reglas(reglas_json),
        ))
    })();
    r.map(|a| a_json(&a)).unwrap_or_else(error)
}

/// Cruza movimientos (CSV o xlsx exportado de Yape/banco) con saldos pendientes.
#[wasm_bindgen]
pub fn conciliar(pedidos_json: &str, bytes: &[u8], nombre_archivo: &str) -> String {
    let r = (|| -> Result<cobros::ResultadoConciliacion, String> {
        let pedidos: Vec<Pedido> = leer(pedidos_json, "los pedidos")?;
        let hoja = shalom_excel::leer_hoja(bytes, nombre_archivo)?;
        let movs: Vec<cobros::Movimiento> = hoja
            .filas
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let t = |k: &str| {
                    f.iter()
                        .find(|(c, _)| agencias::normalizar_texto_simple(c) == k)
                        .map(|(_, v)| v.clone())
                };
                cobros::Movimiento {
                    id: t("id").unwrap_or_else(|| format!("M{}", i + 1)),
                    monto: csv::numero(&t("monto").unwrap_or_default()),
                    fecha: t("fecha").unwrap_or_default(),
                    de: t("de"),
                    nota: t("nota").or_else(|| t("mensaje")),
                }
            })
            .collect();
        Ok(cobros::conciliar(&pedidos, &movs))
    })();
    r.map(|x| a_json(&x)).unwrap_or_else(error)
}

/// Saldo pendiente de un pedido.
#[wasm_bindgen]
pub fn saldo(pedido_json: &str) -> f64 {
    serde_json::from_str::<Pedido>(pedido_json)
        .map(|p| plazos::saldo_pendiente(&p))
        .unwrap_or(0.0)
}

/// Estados a los que puede pasar el pedido (para mostrar solo botones válidos).
#[wasm_bindgen]
pub fn siguientes_estados(estado: &str) -> String {
    let e = shalom_core::EstadoEnvio::desde_texto(estado).unwrap_or_default();
    a_json(&plazos::siguientes(e))
}

/// Rótulo en PDF (sin la clave de recojo). Devuelve los bytes; vacío si el pedido no se lee.
#[wasm_bindgen]
pub fn rotulo_pdf(pedido_json: &str, catalogo_json: &str, origen: &str) -> Vec<u8> {
    let Ok(p) = leer::<Pedido>(pedido_json, "el pedido") else {
        return Vec::new();
    };
    let cat: Vec<Agencia> = leer(catalogo_json, "el catálogo").unwrap_or_default();
    let agencia = p
        .agencia_destino_id
        .as_deref()
        .and_then(|id| cat.iter().find(|a| a.id == id));
    rotulo::rotulo_pdf(&p, agencia, Some(origen).filter(|o| !o.trim().is_empty()))
}

/// `{departamento: {provincia: [distritos]}}` con las agencias que reciben envíos.
#[wasm_bindgen]
pub fn ubigeo(catalogo_json: &str) -> String {
    match leer::<Vec<Agencia>>(catalogo_json, "el catálogo") {
        Ok(c) => a_json(&agencias::ubigeo(&c)),
        Err(e) => error(e),
    }
}

/// Agencias que reciben envíos en un lugar (lo vacío no filtra).
#[wasm_bindgen]
pub fn agencias_en(
    catalogo_json: &str,
    departamento: &str,
    provincia: &str,
    distrito: &str,
) -> String {
    match leer::<Vec<Agencia>>(catalogo_json, "el catálogo") {
        Ok(c) => a_json(&agencias::agencias_en(
            &c,
            departamento,
            provincia,
            distrito,
        )),
        Err(e) => error(e),
    }
}

/// Precio de referencia según la tabla de tarifas de la tienda.
#[wasm_bindgen]
pub fn cotizar(
    tabla_json: &str,
    catalogo_json: &str,
    paquete: &str,
    origen_id: &str,
    destino_id: &str,
) -> String {
    let tabla: tarifas::TablaTarifas = match leer(tabla_json, "la tabla de tarifas") {
        Ok(t) => t,
        Err(e) => return error(e),
    };
    let cat: Vec<Agencia> = match leer(catalogo_json, "el catálogo") {
        Ok(c) => c,
        Err(e) => return error(e),
    };
    let Some(paq) = TipoPaquete::desde_texto(paquete) else {
        return error(format!("Paquete \"{paquete}\" desconocido."));
    };
    let buscar = |id: &str| cat.iter().find(|a| a.id == id);
    match (buscar(origen_id), buscar(destino_id)) {
        (Some(o), Some(d)) => a_json(&tarifas::cotizar(&tabla, paq, o, d)),
        _ => error("Elige la agencia de origen y la de destino."),
    }
}
