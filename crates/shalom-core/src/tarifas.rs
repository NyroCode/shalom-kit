//! Tarifas de referencia: una tabla que la tienda llena con lo que le cobra Shalom.
//!
//! El kit no consulta precios en Shalom. Cada tienda (o la comunidad) mantiene su tabla
//! en `datos/tarifas.json`; `datos/tarifas.ejemplo.json` trae precios de EJEMPLO que no
//! son de Shalom. El resultado siempre se marca como referencial.

use serde::{Deserialize, Serialize};

use crate::agencias::normalizar_texto_simple;
use crate::tipos::{Agencia, TipoPaquete};

/// Distancia simple entre origen y destino, que es como cambian casi todas las tarifas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Zona {
    MismaProvincia,
    MismoDepartamento,
    OtroDepartamento,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilaTarifa {
    pub paquete: TipoPaquete,
    pub zona: Zona,
    pub precio: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct TablaTarifas {
    /// true si son precios de ejemplo que la tienda todavía no cambió.
    #[serde(default)]
    pub ejemplo: bool,
    /// De dónde salen los precios y cuándo se revisaron.
    #[serde(default)]
    pub fuente: String,
    pub filas: Vec<FilaTarifa>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cotizacion {
    pub zona: Zona,
    pub precio: Option<f64>,
    pub nota: String,
}

pub fn zona(origen: &Agencia, destino: &Agencia) -> Zona {
    let n = normalizar_texto_simple;
    if n(&origen.departamento) != n(&destino.departamento) {
        Zona::OtroDepartamento
    } else if n(&origen.provincia) != n(&destino.provincia) {
        Zona::MismoDepartamento
    } else {
        Zona::MismaProvincia
    }
}

/// Precio de referencia para un paquete entre dos agencias.
pub fn cotizar(
    tabla: &TablaTarifas,
    paquete: TipoPaquete,
    origen: &Agencia,
    destino: &Agencia,
) -> Cotizacion {
    let z = zona(origen, destino);
    let precio = tabla
        .filas
        .iter()
        .find(|f| f.paquete == paquete && f.zona == z)
        .map(|f| f.precio);
    let nota = match (precio, tabla.ejemplo) {
        (None, _) => format!(
            "No hay precio para {} en esta zona. Agrégalo a tu tabla de tarifas.",
            paquete.texto()
        ),
        (Some(_), true) => {
            "Precio de EJEMPLO, no es de Shalom. Cámbialo por el que ves al cotizar en Shalom Pro."
                .into()
        }
        (Some(_), false) => format!(
            "Referencial, según tu tabla ({}). El precio final lo da Shalom al registrar.",
            if tabla.fuente.is_empty() {
                "sin fuente"
            } else {
                &tabla.fuente
            }
        ),
    };
    Cotizacion {
        zona: z,
        precio,
        nota,
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::prueba::catalogo;

    fn tabla() -> TablaTarifas {
        serde_json::from_str(include_str!("../../../datos/tarifas.ejemplo.json")).unwrap()
    }

    #[test]
    fn calcula_la_zona() {
        let c = catalogo();
        let (cayma, cerro, olivos) = (&c[2], &c[0], &c[3]);
        assert_eq!(zona(cayma, cerro), Zona::MismaProvincia);
        assert_eq!(zona(cayma, olivos), Zona::OtroDepartamento);
    }

    #[test]
    fn cotiza_y_avisa_que_es_ejemplo() {
        let c = catalogo();
        let r = cotizar(&tabla(), TipoPaquete::S, &c[2], &c[3]);
        assert!(r.precio.unwrap() > 0.0);
        assert!(r.nota.contains("EJEMPLO"));
        let r = cotizar(&TablaTarifas::default(), TipoPaquete::S, &c[2], &c[3]);
        assert_eq!(r.precio, None);
        assert!(r.nota.contains("Agrégalo"));
    }
}
