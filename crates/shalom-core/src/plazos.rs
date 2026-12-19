//! Ciclo de vida del envío y alertas del día (almacén, abandono, retornos, saldos).
//!
//! Todo es puro: la hora actual se pasa como parámetro (`ahora`) para poder probarlo.

use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};

use crate::config::Reglas;
use crate::tipos::{
    EstadoEnvio as E, Evento, FuenteEvento, MetodoCobro, Pedido, DETALLE_AVISO_LLEGADA,
    DETALLE_RECOJO_CONFIRMADO,
};

/// Estados a los que se puede pasar desde cada estado. Cualquier otro salto se rechaza.
pub fn siguientes(de: E) -> &'static [E] {
    match de {
        E::Borrador => &[E::Listo, E::Anulado],
        E::Listo => &[E::Borrador, E::GuiaCreada, E::Anulado],
        E::GuiaCreada => &[
            E::EnOrigen,
            E::EnTransito,
            E::EnDestino,
            E::Entregado,
            E::Anulado,
        ],
        E::EnOrigen => &[E::EnTransito, E::EnDestino, E::Entregado, E::Retorno],
        E::EnTransito => &[E::EnDestino, E::Entregado, E::Retorno],
        E::EnDestino => &[E::Entregado, E::Retorno],
        // Un "entregado" puede resultar ser un retorno (ver `sospecha_retorno`).
        E::Entregado => &[E::Retorno],
        E::Retorno | E::Anulado => &[],
    }
}

pub fn puede_pasar(de: E, a: E) -> bool {
    de == a || siguientes(de).contains(&a)
}

/// Registra un nuevo estado. Devuelve un pedido nuevo; no cambia el original.
/// Si el estado es el mismo que el actual, no agrega un evento duplicado.
pub fn registrar_estado(pedido: &Pedido, evento: Evento) -> Result<Pedido, String> {
    if !puede_pasar(pedido.estado, evento.estado) {
        return Err(format!(
            "No se puede pasar de \"{}\" a \"{}\" (pedido {}).",
            pedido.estado.texto(),
            evento.estado.texto(),
            pedido.codigo
        ));
    }
    let mut nuevo = pedido.clone();
    if pedido.estado != evento.estado {
        nuevo.estado = evento.estado;
        nuevo.eventos.push(evento);
    }
    Ok(nuevo)
}

pub fn parsear_fecha(iso: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(iso.trim()).ok()
}

/// Fecha del último evento con ese estado.
fn fecha_de(pedido: &Pedido, estado: E) -> Option<DateTime<FixedOffset>> {
    pedido
        .eventos
        .iter()
        .rev()
        .find(|e| e.estado == estado)
        .and_then(|e| parsear_fecha(&e.fecha))
}

fn horas_entre(desde: DateTime<FixedOffset>, hasta: DateTime<FixedOffset>) -> f64 {
    (hasta - desde).num_seconds() as f64 / 3600.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TipoAlerta {
    /// Guía creada y el paquete aún no entra a Shalom.
    DejarEnAgencia,
    /// Llegó a destino: mandar clave y plazo.
    AvisarLlegada,
    /// Se acaban las horas gratis.
    VenceAlmacenGratis,
    /// Ya corre el cobro de almacén.
    CobraAlmacen,
    /// Cerca de los días de abandono.
    RiesgoAbandono,
    /// "Entregado" después de muchos días en destino.
    SospechaRetorno,
    /// Llegó y aún no paga el saldo.
    SaldoPendiente,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Urgencia {
    Alta,
    Media,
    Baja,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Alerta {
    pub tipo: TipoAlerta,
    pub codigo: String,
    /// Qué hacer, en una frase.
    pub mensaje: String,
    pub urgencia: Urgencia,
}

fn redondear2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

pub fn total_pagado(pedido: &Pedido) -> f64 {
    redondear2(pedido.pagos.iter().map(|p| p.monto).sum())
}

pub fn saldo_pendiente(pedido: &Pedido) -> f64 {
    redondear2((pedido.total - total_pagado(pedido)).max(0.0))
}

/// La tienda cobra el saldo antes de pasar la clave (con cobro seguro, cobra Shalom).
pub fn cobra_la_tienda(pedido: &Pedido) -> bool {
    matches!(
        pedido.metodo_cobro,
        MetodoCobro::AdelantoYSaldo | MetodoCobro::ContraentregaTienda
    )
}

/// Falta cobrar algo antes de pasar la clave.
pub fn debe_saldo(pedido: &Pedido) -> bool {
    cobra_la_tienda(pedido) && saldo_pendiente(pedido) > 0.0
}

/// Qué hay que hacer hoy con un pedido.
pub fn alertas_de(pedido: &Pedido, ahora: DateTime<FixedOffset>, r: &Reglas) -> Vec<Alerta> {
    let mut out = Vec::new();
    let mut alerta = |tipo, urgencia, mensaje: String| {
        out.push(Alerta {
            tipo,
            codigo: pedido.codigo.clone(),
            mensaje,
            urgencia,
        })
    };

    if pedido.estado == E::GuiaCreada {
        if let Some(creada) = fecha_de(pedido, E::GuiaCreada) {
            let horas = horas_entre(creada, ahora);
            if horas >= r.horas_para_dejar_en_agencia * 0.75 {
                let urgencia = if horas >= r.horas_para_dejar_en_agencia {
                    Urgencia::Alta
                } else {
                    Urgencia::Media
                };
                alerta(
                    TipoAlerta::DejarEnAgencia,
                    urgencia,
                    format!(
                        "Lleva {} h con guía creada: déjalo en la agencia (Shalom da {} h).",
                        horas.floor(),
                        r.horas_para_dejar_en_agencia
                    ),
                );
            }
        }
    }

    if pedido.estado == E::EnDestino {
        if let Some(llego) = fecha_de(pedido, E::EnDestino) {
            let horas = horas_entre(llego, ahora);
            let dias = horas / 24.0;
            let avisado = pedido.eventos.iter().any(|e| {
                e.fuente == FuenteEvento::Sistema
                    && e.detalle.as_deref() == Some(DETALLE_AVISO_LLEGADA)
            });
            if !avisado {
                alerta(
                    TipoAlerta::AvisarLlegada,
                    Urgencia::Alta,
                    "Llegó a la agencia: avisa al cliente con su clave y el plazo de recojo."
                        .into(),
                );
            }
            if horas >= r.horas_gratis_en_agencia {
                alerta(
                    TipoAlerta::CobraAlmacen,
                    Urgencia::Alta,
                    format!("Lleva {} días en agencia: ya puede correr el cobro de almacén. Llama al cliente.", dias.floor()),
                );
            } else if horas >= r.horas_gratis_en_agencia - 12.0 {
                alerta(
                    TipoAlerta::VenceAlmacenGratis,
                    Urgencia::Media,
                    format!(
                        "Quedan {} h de almacén gratis. Recuérdale al cliente.",
                        (r.horas_gratis_en_agencia - horas).ceil()
                    ),
                );
            }
            if dias >= r.dias_abandono - 7.0 {
                alerta(
                    TipoAlerta::RiesgoAbandono,
                    Urgencia::Alta,
                    format!("Lleva {} días: a los {} Shalom puede darlo por abandonado. Decide si lo recoges.", dias.floor(), r.dias_abandono),
                );
            }
            if debe_saldo(pedido) {
                alerta(
                    TipoAlerta::SaldoPendiente,
                    Urgencia::Media,
                    format!(
                        "Falta cobrar S/ {:.2} antes de pasar la clave.",
                        saldo_pendiente(pedido)
                    ),
                );
            }
        }
    }

    if let Some(m) = sospecha_retorno(pedido, r) {
        alerta(TipoAlerta::SospechaRetorno, Urgencia::Media, m);
    }
    out
}

/// Shalom a veces cierra los retornos como "Entregado". Si un paquete pasó
/// muchos días en destino antes de "entregarse", lo marcamos para revisar a mano.
pub fn sospecha_retorno(pedido: &Pedido, r: &Reglas) -> Option<String> {
    if pedido.estado != E::Entregado {
        return None;
    }
    if pedido.eventos.iter().any(|e| {
        e.fuente == FuenteEvento::Manual && e.detalle.as_deref() == Some(DETALLE_RECOJO_CONFIRMADO)
    }) {
        return None;
    }
    let dias = horas_entre(
        fecha_de(pedido, E::EnDestino)?,
        fecha_de(pedido, E::Entregado)?,
    ) / 24.0;
    (dias >= r.dias_sospecha_retorno).then(|| {
        format!("Figura entregado tras {} días en agencia: puede ser un retorno. Confirma con el cliente o con la agencia.", dias.floor())
    })
}

/// Todas las alertas de una lista, las urgentes primero.
pub fn alertas_del_dia(
    pedidos: &[Pedido],
    ahora: DateTime<FixedOffset>,
    r: &Reglas,
) -> Vec<Alerta> {
    let mut a: Vec<Alerta> = pedidos
        .iter()
        .flat_map(|p| alertas_de(p, ahora, r))
        .collect();
    a.sort_by_key(|x| x.urgencia);
    a
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::prueba::pedido;
    use crate::tipos::{MedioPago, Pago};

    fn f(s: &str) -> DateTime<FixedOffset> {
        parsear_fecha(s).unwrap()
    }
    fn ev(estado: E, fecha: &str, fuente: FuenteEvento, detalle: Option<&str>) -> Evento {
        Evento {
            estado,
            fecha: fecha.into(),
            fuente,
            detalle: detalle.map(str::to_string),
        }
    }
    fn en_destino_desde(iso: &str) -> Pedido {
        let mut p = pedido("A1B2");
        p.estado = E::EnDestino;
        p.eventos = vec![ev(E::EnDestino, iso, FuenteEvento::RastreoPublico, None)];
        p
    }
    fn tipos(a: Vec<Alerta>) -> Vec<TipoAlerta> {
        a.into_iter().map(|x| x.tipo).collect()
    }

    #[test]
    fn rechaza_saltos_imposibles() {
        let err = registrar_estado(
            &pedido("A"),
            ev(E::Entregado, "x", FuenteEvento::Manual, None),
        )
        .unwrap_err();
        assert!(err.contains("No se puede pasar"));
    }

    #[test]
    fn no_duplica_eventos() {
        let mut p = pedido("A");
        p.estado = E::EnTransito;
        assert_eq!(
            registrar_estado(&p, ev(E::EnTransito, "x", FuenteEvento::Manual, None)).unwrap(),
            p
        );
    }

    #[test]
    fn avisa_llegada_y_almacen_por_vencer() {
        let a = alertas_de(
            &en_destino_desde("2026-12-01T08:00:00Z"),
            f("2026-12-02T22:00:00Z"),
            &Reglas::default(),
        );
        assert_eq!(
            tipos(a),
            vec![TipoAlerta::AvisarLlegada, TipoAlerta::VenceAlmacenGratis]
        );
    }

    #[test]
    fn cobra_almacen_y_riesgo_abandono() {
        let t = tipos(alertas_de(
            &en_destino_desde("2026-12-01T08:00:00Z"),
            f("2026-12-25T08:00:00Z"),
            &Reglas::default(),
        ));
        assert!(t.contains(&TipoAlerta::CobraAlmacen) && t.contains(&TipoAlerta::RiesgoAbandono));
    }

    #[test]
    fn no_repite_aviso_de_llegada() {
        let mut p = en_destino_desde("2026-12-01T08:00:00Z");
        p.eventos.push(ev(
            E::EnDestino,
            "2026-12-01T09:00:00Z",
            FuenteEvento::Sistema,
            Some(DETALLE_AVISO_LLEGADA),
        ));
        assert!(alertas_de(&p, f("2026-12-01T10:00:00Z"), &Reglas::default()).is_empty());
    }

    #[test]
    fn recuerda_saldo() {
        let mut p = en_destino_desde("2026-12-01T08:00:00Z");
        p.metodo_cobro = MetodoCobro::AdelantoYSaldo;
        p.total = 90.0;
        p.pagos = vec![Pago {
            monto: 30.0,
            fecha: String::new(),
            medio: MedioPago::Yape,
            referencia: None,
        }];
        assert_eq!(saldo_pendiente(&p), 60.0);
        assert!(tipos(alertas_de(
            &p,
            f("2026-12-01T09:00:00Z"),
            &Reglas::default()
        ))
        .contains(&TipoAlerta::SaldoPendiente));
    }

    #[test]
    fn guia_sin_dejar_en_agencia() {
        let mut p = pedido("A");
        p.estado = E::GuiaCreada;
        p.eventos = vec![ev(
            E::GuiaCreada,
            "2026-12-01T08:00:00Z",
            FuenteEvento::Manual,
            None,
        )];
        let a = alertas_de(&p, f("2026-12-02T09:00:00Z"), &Reglas::default());
        assert_eq!(
            (a[0].tipo, a[0].urgencia),
            (TipoAlerta::DejarEnAgencia, Urgencia::Alta)
        );
    }

    #[test]
    fn sospecha_retorno_tras_muchos_dias() {
        let mut p = pedido("A");
        p.estado = E::Entregado;
        p.eventos = vec![
            ev(
                E::EnDestino,
                "2026-11-01T08:00:00Z",
                FuenteEvento::RastreoPublico,
                None,
            ),
            ev(
                E::Entregado,
                "2026-11-25T08:00:00Z",
                FuenteEvento::RastreoPublico,
                None,
            ),
        ];
        assert!(sospecha_retorno(&p, &Reglas::default())
            .unwrap()
            .contains("24 días"));
        p.eventos.push(ev(
            E::Entregado,
            "2026-11-26T08:00:00Z",
            FuenteEvento::Manual,
            Some(DETALLE_RECOJO_CONFIRMADO),
        ));
        assert_eq!(sospecha_retorno(&p, &Reglas::default()), None);
    }

    #[test]
    fn ordena_por_urgencia() {
        let mut b = en_destino_desde("2026-12-01T08:00:00Z");
        b.codigo = "Z".into();
        let a = alertas_del_dia(
            &[en_destino_desde("2026-12-01T08:00:00Z"), b],
            f("2026-12-02T22:00:00Z"),
            &Reglas::default(),
        );
        assert_eq!(a.first().unwrap().urgencia, Urgencia::Alta);
        assert_eq!(a.last().unwrap().urgencia, Urgencia::Media);
    }

    #[test]
    fn contraentrega_sin_pagos_avisa_el_saldo() {
        let mut p = pedido("P02");
        p.metodo_cobro = MetodoCobro::ContraentregaTienda;
        p.total = 120.0;
        p.pagos.clear();
        p.estado = E::EnDestino;
        p.eventos = vec![Evento {
            estado: E::EnDestino,
            fecha: "2026-12-19T09:00:00-05:00".into(),
            fuente: FuenteEvento::Manual,
            detalle: None,
        }];
        let ahora = parsear_fecha("2026-12-19T10:00:00-05:00").unwrap();
        let a = alertas_de(&p, ahora, &Reglas::default());
        assert!(
            a.iter()
                .any(|x| x.tipo == TipoAlerta::SaldoPendiente && x.mensaje.contains("120.00")),
            "{a:?}"
        );
        assert!(debe_saldo(&p));
    }
}
