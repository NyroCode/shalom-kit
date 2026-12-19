//! Cuadrar pagos recibidos (Yape, Plin, transferencias) con saldos pendientes.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::agencias::normalizar_texto_simple;
use crate::plazos::saldo_pendiente;
use crate::tipos::{EstadoEnvio, MetodoCobro, Pedido};

/// Un movimiento recibido (por ejemplo, exportado de Yape o del banco).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Movimiento {
    pub id: String,
    pub monto: f64,
    #[serde(default)]
    pub fecha: String,
    /// Nombre que muestra Yape/Plin o el banco.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub de: Option<String>,
    /// Mensaje o glosa; si el cliente puso el código del pedido, se usa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nota: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotivoCruce {
    CodigoEnNota,
    MontoUnico,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cruce {
    pub movimiento_id: String,
    pub codigo: String,
    pub monto: f64,
    /// Por qué se cruzó: así la persona puede revisarlo.
    pub motivo: MotivoCruce,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dudoso {
    pub movimiento_id: String,
    pub codigos: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ResultadoConciliacion {
    pub cruzados: Vec<Cruce>,
    /// Movimientos que calzan con más de un pedido: los revisa una persona.
    pub dudosos: Vec<Dudoso>,
    pub sin_pedido: Vec<String>,
    pub pedidos_sin_pago: Vec<String>,
}

fn nota_contiene_codigo(nota: &str, codigo: &str) -> bool {
    let codigo = normalizar_texto_simple(codigo);
    !codigo.is_empty()
        && normalizar_texto_simple(nota)
            .split(' ')
            .any(|palabra| palabra == codigo)
}

/// Cruza pagos con pedidos que esperan un pago de la tienda. Primero por código en la
/// nota; después por monto exacto solo si hay un único pedido con ese saldo.
/// Nunca adivina: lo ambiguo va a `dudosos`.
pub fn conciliar(pedidos: &[Pedido], movimientos: &[Movimiento]) -> ResultadoConciliacion {
    let con_saldo: Vec<&Pedido> = pedidos
        .iter()
        .filter(|p| p.estado != EstadoEnvio::Anulado)
        .filter(|p| {
            matches!(
                p.metodo_cobro,
                MetodoCobro::AdelantoYSaldo | MetodoCobro::ContraentregaTienda
            )
        })
        .filter(|p| saldo_pendiente(p) > 0.0)
        .collect();
    let mut usados: HashSet<&str> = HashSet::new();
    let mut r = ResultadoConciliacion::default();

    for m in movimientos {
        let nota = m.nota.as_deref().unwrap_or("");
        let por_codigo: Vec<&&Pedido> = con_saldo
            .iter()
            .filter(|p| {
                !usados.contains(p.codigo.as_str()) && nota_contiene_codigo(nota, &p.codigo)
            })
            .collect();
        if let [p] = por_codigo.as_slice() {
            usados.insert(&p.codigo);
            r.cruzados.push(Cruce {
                movimiento_id: m.id.clone(),
                codigo: p.codigo.clone(),
                monto: m.monto,
                motivo: MotivoCruce::CodigoEnNota,
            });
            continue;
        }
        let por_monto: Vec<&&Pedido> = con_saldo
            .iter()
            .filter(|p| {
                !usados.contains(p.codigo.as_str()) && (saldo_pendiente(p) - m.monto).abs() < 0.005
            })
            .collect();
        if por_codigo.is_empty() {
            if let [p] = por_monto.as_slice() {
                usados.insert(&p.codigo);
                r.cruzados.push(Cruce {
                    movimiento_id: m.id.clone(),
                    codigo: p.codigo.clone(),
                    monto: m.monto,
                    motivo: MotivoCruce::MontoUnico,
                });
                continue;
            }
        }
        if por_codigo.len() > 1 || por_monto.len() > 1 {
            let mut codigos: Vec<String> = Vec::new();
            for p in por_codigo.iter().chain(&por_monto) {
                if !codigos.contains(&p.codigo) {
                    codigos.push(p.codigo.clone());
                }
            }
            r.dudosos.push(Dudoso {
                movimiento_id: m.id.clone(),
                codigos,
            });
        } else {
            r.sin_pedido.push(m.id.clone());
        }
    }
    r.pedidos_sin_pago = con_saldo
        .iter()
        .filter(|p| !usados.contains(p.codigo.as_str()))
        .map(|p| p.codigo.clone())
        .collect();
    r
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::prueba::pedido;
    use crate::tipos::{MedioPago, Pago};

    fn con_saldo(codigo: &str, saldo: f64) -> Pedido {
        let mut p = pedido(codigo);
        p.metodo_cobro = MetodoCobro::AdelantoYSaldo;
        p.total = 30.0 + saldo;
        p.pagos = vec![Pago {
            monto: 30.0,
            fecha: String::new(),
            medio: MedioPago::Yape,
            referencia: None,
        }];
        p
    }
    fn mov(id: &str, monto: f64, nota: Option<&str>) -> Movimiento {
        Movimiento {
            id: id.into(),
            monto,
            fecha: String::new(),
            de: None,
            nota: nota.map(str::to_string),
        }
    }

    #[test]
    fn cruza_por_codigo_y_por_monto_unico() {
        let r = conciliar(
            &[con_saldo("A1B2", 59.9), con_saldo("C3D4", 20.0)],
            &[mov("Y1", 59.9, Some("saldo a1b2")), mov("Y2", 20.0, None)],
        );
        let c: Vec<_> = r
            .cruzados
            .iter()
            .map(|c| (c.movimiento_id.as_str(), c.codigo.as_str(), c.motivo))
            .collect();
        assert_eq!(
            c,
            vec![
                ("Y1", "A1B2", MotivoCruce::CodigoEnNota),
                ("Y2", "C3D4", MotivoCruce::MontoUnico)
            ]
        );
        assert!(r.pedidos_sin_pago.is_empty());
    }

    #[test]
    fn no_adivina_con_montos_iguales() {
        let r = conciliar(
            &[con_saldo("A", 20.0), con_saldo("B", 20.0)],
            &[mov("Y", 20.0, None)],
        );
        assert!(r.cruzados.is_empty());
        assert_eq!(
            r.dudosos,
            vec![Dudoso {
                movimiento_id: "Y".into(),
                codigos: vec!["A".into(), "B".into()]
            }]
        );
    }

    #[test]
    fn ignora_pedidos_ya_pagados() {
        let r = conciliar(&[pedido("PAGADO")], &[mov("Y", 100.0, None)]);
        assert_eq!(r.sin_pedido, vec!["Y"]);
    }
}
