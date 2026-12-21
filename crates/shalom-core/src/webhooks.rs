//! Avisos a otro sistema (webhooks) cuando un pedido cambia de estado.
//!
//! Cada aviso es un POST JSON firmado. Quien lo recibe comprueba la firma así:
//! `HMAC-SHA256(secreto, t + "." + cuerpo)` en hexadecimal, y la compara con la
//! cabecera `X-Shalom-Kit-Signature: t=<segundos>,v1=<firma>`.
//! Con `id_evento` se evita procesar dos veces el mismo aviso.

use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::Sha256;

use crate::plazos::saldo_pendiente;
use crate::tipos::{EstadoEnvio, Pedido};

/// Nombre del evento que se manda cuando cambia el estado de un pedido.
pub const EVENTO_ESTADO: &str = "pedido.estado_cambiado";

/// Firma `t + "." + cuerpo` con el secreto. Devuelve la firma en hexadecimal.
pub fn firmar(secreto: &str, t: i64, cuerpo: &str) -> String {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(secreto.as_bytes()).expect("HMAC acepta cualquier largo");
    mac.update(format!("{t}.{cuerpo}").as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Valor de la cabecera `X-Shalom-Kit-Signature`.
pub fn cabecera_firma(secreto: &str, t: i64, cuerpo: &str) -> String {
    format!("t={t},v1={}", firmar(secreto, t, cuerpo))
}

/// Comprueba una cabecera `t=...,v1=...` (para quien recibe los avisos y para las pruebas).
pub fn firma_valida(secreto: &str, cabecera: &str, cuerpo: &str) -> bool {
    let mut t = None;
    let mut v1 = None;
    for parte in cabecera.split(',') {
        match parte.trim().split_once('=') {
            Some(("t", v)) => t = v.parse::<i64>().ok(),
            Some(("v1", v)) => v1 = Some(v.to_string()),
            _ => {}
        }
    }
    match (t, v1) {
        (Some(t), Some(v1)) => {
            let esperado = firmar(secreto, t, cuerpo);
            esperado.len() == v1.len()
                && esperado
                    .bytes()
                    .zip(v1.bytes())
                    .fold(0u8, |a, (x, y)| a | (x ^ y))
                    == 0
        }
        _ => false,
    }
}

/// Arma el aviso de cambio de estado. `antes` es el estado previo.
pub fn evento_estado(antes: EstadoEnvio, p: &Pedido, fecha: &str) -> Value {
    let id_evento = format!(
        "{EVENTO_ESTADO}:{}:{}:{}",
        p.codigo,
        p.estado.texto(),
        p.eventos.len()
    );
    json!({
        "evento": EVENTO_ESTADO,
        "id_evento": id_evento,
        "fecha": fecha,
        "datos": {
            "codigo": p.codigo,
            "estado": p.estado.texto(),
            "estado_anterior": antes.texto(),
            "guia": p.guia,
            "saldo_por_cobrar": saldo_pendiente(p),
            "agencia_destino_id": p.agencia_destino_id,
        }
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::prueba::pedido;

    #[test]
    fn firma_conocida() {
        // Calculado con Python: hmac.new(b"secreto", b"1700000000.{}", sha256).
        assert_eq!(
            firmar("secreto", 1_700_000_000, "{}"),
            "0ba33ff95d560c7f4d12402cc855bdcb62728f072771ff1cf53a1a2923dc1994"
        );
    }

    #[test]
    fn la_firma_se_comprueba_y_detecta_cambios() {
        let c = cabecera_firma("s3cr3t", 1_766_000_000, r#"{"a":1}"#);
        assert!(firma_valida("s3cr3t", &c, r#"{"a":1}"#));
        assert!(!firma_valida("s3cr3t", &c, r#"{"a":2}"#));
        assert!(!firma_valida("otro", &c, r#"{"a":1}"#));
        assert!(!firma_valida("s3cr3t", "basura", r#"{"a":1}"#));
    }

    #[test]
    fn evento_de_estado_trae_lo_que_hace_falta() {
        let mut p = pedido("A1B2");
        p.estado = EstadoEnvio::EnDestino;
        let e = evento_estado(EstadoEnvio::EnTransito, &p, "2026-12-21T10:00:00-05:00");
        assert_eq!(e["evento"], EVENTO_ESTADO);
        assert_eq!(e["datos"]["estado"], "en_destino");
        assert_eq!(e["datos"]["estado_anterior"], "en_transito");
        assert_eq!(e["datos"]["saldo_por_cobrar"], 0.0);
        assert!(e["id_evento"].as_str().unwrap().contains("A1B2"));
    }
}
