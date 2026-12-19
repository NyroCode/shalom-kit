//! Mensajes de WhatsApp listos para enviar con un enlace `wa.me`.
//!
//! Las plantillas son texto plano con `{variables}`: cámbialas a tu gusto.
//! Son cortas a propósito: en WhatsApp nadie lee párrafos.

use serde::{Deserialize, Serialize};

use crate::config::Reglas;
use crate::plazos::{debe_saldo, saldo_pendiente};
use crate::tipos::{Agencia, EstadoEnvio, Pedido};
use crate::validar::normalizar_celular;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TipoMensaje {
    GuiaCreada,
    EnTransito,
    EnDestino,
    EnDestinoConSaldo,
    RecordatorioAlmacen,
    Entregado,
}

impl TipoMensaje {
    pub const TODOS: [TipoMensaje; 6] = [
        Self::GuiaCreada,
        Self::EnTransito,
        Self::EnDestino,
        Self::EnDestinoConSaldo,
        Self::RecordatorioAlmacen,
        Self::Entregado,
    ];

    pub fn desde_texto(t: &str) -> Option<Self> {
        serde_json::from_value(serde_json::Value::String(t.trim().to_string())).ok()
    }

    /// Plantilla por defecto.
    pub fn plantilla(self) -> &'static str {
        match self {
            Self::GuiaCreada => "Hola {nombre}, tu pedido {codigo} ya salió por Shalom. N° de orden {numero}, código {codigo_guia}. Te aviso cuando llegue a {agencia}.",
            Self::EnTransito => "Tu pedido {codigo} va en camino a {agencia}.",
            Self::EnDestino => "Tu pedido {codigo} ya está en Shalom {agencia}. Para recogerlo lleva tu DNI y di la clave {clave}. Tienes {horas_gratis} h sin costo de almacén.",
            Self::EnDestinoConSaldo => "Tu pedido {codigo} ya está en Shalom {agencia}. Falta el saldo de S/ {saldo}; apenas lo yapees te paso la clave para recogerlo.",
            Self::RecordatorioAlmacen => "Tu pedido {codigo} sigue en Shalom {agencia}. Recógelo hoy para que no te cobren almacén. Clave: {clave}.",
            Self::Entregado => "Gracias por tu compra, {nombre}. Si algo no llegó bien, escríbeme por aquí.",
        }
    }
}

/// Reemplaza `{variable}` por su valor; deja `{variable}` si no hay valor.
pub fn rellenar(plantilla: &str, valor: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(plantilla.len() + 32);
    let mut resto = plantilla;
    while let Some(i) = resto.find('{') {
        out.push_str(&resto[..i]);
        match resto[i..].find('}') {
            Some(j) => {
                let clave = &resto[i + 1..i + j];
                match valor(clave).filter(|v| !v.is_empty()) {
                    Some(v) => out.push_str(&v),
                    None => out.push_str(&resto[i..=i + j]),
                }
                resto = &resto[i + j + 1..];
            }
            None => {
                out.push_str(&resto[i..]);
                resto = "";
            }
        }
    }
    out.push_str(resto);
    out
}

/// El mensaje que corresponde al estado actual del pedido.
pub fn mensaje_para_estado(p: &Pedido) -> Option<TipoMensaje> {
    match p.estado {
        EstadoEnvio::GuiaCreada => Some(TipoMensaje::GuiaCreada),
        EstadoEnvio::EnOrigen | EstadoEnvio::EnTransito => Some(TipoMensaje::EnTransito),
        EstadoEnvio::EnDestino if debe_saldo(p) => Some(TipoMensaje::EnDestinoConSaldo),
        EstadoEnvio::EnDestino => Some(TipoMensaje::EnDestino),
        EstadoEnvio::Entregado => Some(TipoMensaje::Entregado),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MensajeListo {
    pub tipo: TipoMensaje,
    pub texto: String,
    /// Enlace wa.me: la persona lo abre y toca Enviar. No usa API de pago ni envía nada solo.
    pub enlace: String,
    /// Variables que quedaron sin valor; si hay alguna, no mandes el mensaje así.
    pub faltan: Vec<String>,
}

/// Codifica para URL (RFC 3986, solo deja sin tocar letras ASCII, dígitos y `-_.~`).
pub fn codificar_url(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn armar_mensaje(
    p: &Pedido,
    tipo: TipoMensaje,
    agencia: Option<&Agencia>,
    r: &Reglas,
    plantilla: Option<&str>,
) -> MensajeListo {
    // Con saldo pendiente nunca se pasa la clave, aunque pidan el aviso de llegada a mano.
    let debe = debe_saldo(p);
    let tipo = if debe && tipo == TipoMensaje::EnDestino {
        TipoMensaje::EnDestinoConSaldo
    } else {
        tipo
    };
    let texto = rellenar(plantilla.unwrap_or(tipo.plantilla()), |k| match k {
        "nombre" => Some(
            p.destinatario
                .nombre
                .as_deref()
                .and_then(|n| n.split_whitespace().next())
                .unwrap_or("hola")
                .to_string(),
        ),
        "codigo" => Some(p.codigo.clone()),
        "numero" => p.guia.as_ref().map(|g| g.numero.clone()),
        "codigo_guia" => p.guia.as_ref().map(|g| g.codigo.clone()),
        "agencia" => agencia
            .map(|a| a.nombre.clone())
            .or_else(|| p.agencia_destino_texto.clone()),
        "clave" if debe => None,
        "clave" => p.clave.clone(),
        "horas_gratis" => Some(format!("{}", r.horas_gratis_en_agencia)),
        "saldo" => Some(format!("{:.2}", saldo_pendiente(p))),
        _ => None,
    });
    let mut faltan = Vec::new();
    let mut resto = texto.as_str();
    while let (Some(i), Some(j)) = (resto.find('{'), resto.find('}')) {
        if j > i {
            faltan.push(resto[i + 1..j].to_string());
        }
        resto = &resto[j + 1..];
    }
    let enlace = format!(
        "https://wa.me/51{}?text={}",
        normalizar_celular(&p.destinatario.celular),
        codificar_url(&texto)
    );
    MensajeListo {
        tipo,
        texto,
        enlace,
        faltan,
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::prueba::pedido;
    use crate::tipos::{MedioPago, MetodoCobro, Pago};

    fn agencia() -> Agencia {
        Agencia {
            id: "EJ-001".into(),
            nombre: "Cerro Colorado".into(),
            departamento: String::new(),
            provincia: String::new(),
            distrito: String::new(),
            direccion: None,
            lat: None,
            lng: None,
            recibe: None,
        }
    }

    #[test]
    fn aviso_de_llegada_con_clave_y_enlace() {
        let mut p = pedido("A1B2");
        p.estado = EstadoEnvio::EnDestino;
        let m = armar_mensaje(
            &p,
            mensaje_para_estado(&p).unwrap(),
            Some(&agencia()),
            &Reglas::default(),
            None,
        );
        assert!(m.texto.contains("clave 9812") && m.texto.contains("48 h"));
        assert!(m
            .enlace
            .starts_with("https://wa.me/51987654321?text=Tu%20pedido"));
        assert!(m.faltan.is_empty());
    }

    #[test]
    fn no_pasa_la_clave_si_falta_saldo() {
        let mut p = pedido("A1B2");
        p.estado = EstadoEnvio::EnDestino;
        p.metodo_cobro = MetodoCobro::AdelantoYSaldo;
        p.total = 90.0;
        p.pagos = vec![Pago {
            monto: 30.0,
            fecha: String::new(),
            medio: MedioPago::Yape,
            referencia: None,
        }];
        let m = armar_mensaje(
            &p,
            mensaje_para_estado(&p).unwrap(),
            None,
            &Reglas::default(),
            None,
        );
        assert_eq!(m.tipo, TipoMensaje::EnDestinoConSaldo);
        assert!(m.texto.contains("S/ 60.00") && !m.texto.contains("9812"));
    }

    #[test]
    fn aviso_de_llegada_pedido_a_mano_tampoco_pasa_la_clave() {
        let mut p = pedido("P22");
        p.estado = EstadoEnvio::EnDestino;
        p.metodo_cobro = MetodoCobro::ContraentregaTienda;
        p.total = 60.0;
        p.pagos.clear();
        let m = armar_mensaje(&p, TipoMensaje::EnDestino, None, &Reglas::default(), None);
        assert_eq!(m.tipo, TipoMensaje::EnDestinoConSaldo);
        assert!(m.texto.contains("S/ 60.00") && !m.texto.contains("9812"));
        // Una plantilla propia con {clave} tampoco la recibe mientras haya saldo.
        let m = armar_mensaje(
            &p,
            TipoMensaje::EnDestino,
            None,
            &Reglas::default(),
            Some("Tu clave es {clave}"),
        );
        assert!(!m.texto.contains("9812") && m.faltan.contains(&"clave".to_string()));
    }

    #[test]
    fn contraentrega_sin_pagos_cobra_antes_de_la_clave() {
        let mut p = pedido("P02");
        p.estado = EstadoEnvio::EnDestino;
        p.metodo_cobro = MetodoCobro::ContraentregaTienda;
        p.total = 120.0;
        p.pagos.clear();
        assert_eq!(
            mensaje_para_estado(&p),
            Some(TipoMensaje::EnDestinoConSaldo)
        );
        // Ya pagó todo: ahora sí va la clave.
        p.pagos = vec![Pago {
            monto: 120.0,
            fecha: String::new(),
            medio: MedioPago::Yape,
            referencia: None,
        }];
        assert_eq!(mensaje_para_estado(&p), Some(TipoMensaje::EnDestino));
    }

    #[test]
    fn avisa_que_datos_faltan() {
        let mut p = pedido("A1B2");
        p.estado = EstadoEnvio::GuiaCreada;
        assert_eq!(
            armar_mensaje(&p, TipoMensaje::GuiaCreada, None, &Reglas::default(), None).faltan,
            vec!["numero", "codigo_guia", "agencia"]
        );
    }

    #[test]
    fn codifica_tildes() {
        assert_eq!(codificar_url("está ñ"), "est%C3%A1%20%C3%B1");
    }
}
