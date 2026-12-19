//! Preparar la tanda del día para la carga masiva de Shalom Pro.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::config::Reglas;
use crate::tipos::{EstadoEnvio, Pedido, Problema};
use crate::validar::validar_pedido;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PedidoApartado {
    pub pedido: Pedido,
    pub problemas: Vec<Problema>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PosibleDuplicado {
    /// Códigos de los pedidos que se parecen.
    pub codigos: Vec<String>,
    pub motivo: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Lote {
    /// Archivos de carga masiva, cada uno con como máximo `max_envios_por_archivo` pedidos.
    pub archivos: Vec<Vec<Pedido>>,
    /// Pedidos que no entran porque les falta algo. Nunca se descartan en silencio.
    pub apartados: Vec<PedidoApartado>,
    /// Pedidos que se parecen demasiado. No se quitan: decide la tienda.
    pub duplicados: Vec<PosibleDuplicado>,
    /// Pedidos que ya tienen guía o están anulados: no van en la carga.
    pub omitidos: Vec<String>,
}

fn clave_duplicado(p: &Pedido) -> String {
    format!(
        "{}|{}|{}|{:.2}",
        p.destinatario.documento,
        p.agencia_destino_id.as_deref().unwrap_or(""),
        p.detalle.as_deref().unwrap_or("").trim().to_lowercase(),
        p.total
    )
}

/// Valida, aparta lo incompleto, señala posibles duplicados y parte en archivos
/// que respetan los límites de Shalom Pro (por archivo y por destinatario).
pub fn armar_lote(pedidos: &[Pedido], r: &Reglas) -> Lote {
    let mut lote = Lote::default();
    let mut validos: Vec<&Pedido> = Vec::new();
    for p in pedidos {
        if p.estado == EstadoEnvio::Anulado || p.guia.is_some() {
            lote.omitidos.push(p.codigo.clone());
            continue;
        }
        let problemas = validar_pedido(p);
        if problemas.is_empty() {
            validos.push(p);
        } else {
            lote.apartados.push(PedidoApartado {
                pedido: p.clone(),
                problemas,
            });
        }
    }

    // BTreeMap para que el orden de los avisos sea estable entre corridas.
    let mut por_clave: BTreeMap<String, Vec<&Pedido>> = BTreeMap::new();
    let mut por_doc: BTreeMap<String, Vec<&Pedido>> = BTreeMap::new();
    for p in &validos {
        por_clave.entry(clave_duplicado(p)).or_default().push(p);
        por_doc
            .entry(format!(
                "{}|{}",
                p.destinatario.documento,
                p.agencia_destino_id.as_deref().unwrap_or("")
            ))
            .or_default()
            .push(p);
    }
    let codigos = |g: &[&Pedido]| g.iter().map(|p| p.codigo.clone()).collect::<Vec<_>>();
    for g in por_clave.values().filter(|g| g.len() > 1) {
        lote.duplicados.push(PosibleDuplicado {
            codigos: codigos(g),
            motivo: "Mismo documento, agencia, detalle y total: ¿se cargó dos veces?".into(),
        });
    }
    for g in por_doc.values().filter(|g| g.len() > 1) {
        let distintos: HashSet<String> = g.iter().map(|p| clave_duplicado(p)).collect();
        if distintos.len() > 1 {
            lote.duplicados.push(PosibleDuplicado {
                codigos: codigos(g),
                motivo: "Mismo destinatario y agencia con contenido distinto: ¿van juntos en un paquete?".into(),
            });
        }
    }

    // Llenar archivos respetando el límite por destinatario: los que exceden pasan al siguiente.
    let mut pendientes = validos;
    while !pendientes.is_empty() {
        let mut archivo = Vec::new();
        let mut cuenta: HashMap<&str, usize> = HashMap::new();
        let mut resto = Vec::new();
        for p in pendientes {
            let n = cuenta.entry(p.destinatario.documento.as_str()).or_default();
            if archivo.len() < r.max_envios_por_archivo && *n < r.max_encomiendas_por_destinatario {
                *n += 1;
                archivo.push(p.clone());
            } else {
                resto.push(p);
            }
        }
        lote.archivos.push(archivo);
        pendientes = resto;
    }
    lote
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::prueba::pedido;
    use crate::tipos::Guia;

    fn con(codigo: &str, doc: &str, detalle: &str) -> Pedido {
        let mut p = pedido(codigo);
        p.destinatario.documento = doc.into();
        p.detalle = Some(detalle.into());
        p
    }

    #[test]
    fn parte_en_archivos_de_50() {
        let ps: Vec<_> = (0..120)
            .map(|i| {
                con(
                    &format!("P{i}"),
                    &format!("{}", 40_000_000 + i),
                    &format!("item {i}"),
                )
            })
            .collect();
        let tam: Vec<_> = armar_lote(&ps, &Reglas::default())
            .archivos
            .iter()
            .map(Vec::len)
            .collect();
        assert_eq!(tam, vec![50, 50, 20]);
    }

    #[test]
    fn maximo_10_por_destinatario() {
        let ps: Vec<_> = (0..12)
            .map(|i| con(&format!("P{i}"), "45678912", &format!("item {i}")))
            .collect();
        let tam: Vec<_> = armar_lote(&ps, &Reglas::default())
            .archivos
            .iter()
            .map(Vec::len)
            .collect();
        assert_eq!(tam, vec![10, 2]);
    }

    #[test]
    fn aparta_incompletos_y_omite_con_guia() {
        let mut mal = pedido("MAL");
        mal.clave = Some("1234".into());
        let mut ya = pedido("YA");
        ya.guia = Some(Guia {
            numero: "123456789".into(),
            codigo: "AB12".into(),
        });
        let l = armar_lote(&[mal, ya], &Reglas::default());
        assert_eq!(l.apartados[0].pedido.codigo, "MAL");
        assert_eq!(l.omitidos, vec!["YA"]);
        assert!(l.archivos.is_empty());
    }

    #[test]
    fn senala_duplicados_sin_quitarlos() {
        let mut c = con("C", "45678912", "gorra");
        c.total = 30.0;
        let l = armar_lote(
            &[
                con("A", "45678912", "polo"),
                con("B", "45678912", "polo"),
                c,
            ],
            &Reglas::default(),
        );
        assert_eq!(l.archivos.concat().len(), 3);
        let grupos: Vec<_> = l.duplicados.iter().map(|d| d.codigos.clone()).collect();
        assert_eq!(grupos, vec![vec!["A", "B"], vec!["A", "B", "C"]]);
    }
}
