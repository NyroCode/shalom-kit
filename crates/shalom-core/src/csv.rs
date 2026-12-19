//! Leer hojas de pedidos (CSV o filas ya leídas de un Excel) y convertirlas en pedidos.
//!
//! Los encabezados se reconocen sin importar tildes, mayúsculas ni espacios.
//! Columnas: codigo, documento, tipo_documento, nombre, celular, agencia_id, agencia,
//! paquete, declaracion, clave, total, adelanto, metodo_cobro, detalle.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::agencias::normalizar_texto_simple;
use crate::tipos::{
    Declaracion, Destinatario, EstadoEnvio, Evento, FuenteEvento, MedioPago, MetodoCobro, Pago,
    Pedido, TipoDocumento, TipoPaquete,
};
use crate::validar::normalizar_celular;

/// Una fila: encabezado → valor, en el orden de las columnas.
pub type Fila = BTreeMap<String, String>;

/// Lee CSV con comillas, coma o punto y coma (Excel en español exporta con ";").
pub fn leer_csv(texto: &str) -> Result<Vec<Fila>, String> {
    let texto = texto.trim_start_matches('\u{feff}');
    let primera = texto.lines().next().unwrap_or("");
    let sep = if primera.matches(';').count() > primera.matches(',').count() {
        b';'
    } else {
        b','
    };
    let mut lector = ::csv::ReaderBuilder::new()
        .delimiter(sep)
        .flexible(true)
        .trim(::csv::Trim::All)
        .from_reader(texto.as_bytes());
    let encabezado: Vec<String> = lector
        .headers()
        .map_err(|e| format!("No se pudo leer el encabezado: {e}"))?
        .iter()
        .map(str::to_string)
        .collect();
    let mut filas = Vec::new();
    for (i, reg) in lector.records().enumerate() {
        let reg = reg.map_err(|e| format!("Fila {}: {e}", i + 2))?;
        if reg.iter().all(str::is_empty) {
            continue;
        }
        filas.push(
            encabezado
                .iter()
                .cloned()
                .zip(reg.iter().map(str::to_string))
                .filter(|(k, _)| !k.is_empty())
                .collect(),
        );
    }
    Ok(filas)
}

fn clave(s: &str) -> String {
    normalizar_texto_simple(s).replace(' ', "")
}

fn tomar(f: &Fila, nombres: &[&str]) -> String {
    let buscados: Vec<String> = nombres.iter().map(|n| clave(n)).collect();
    f.iter()
        .find(|(k, v)| buscados.contains(&clave(k)) && !v.trim().is_empty())
        .map(|(_, v)| v.trim().to_string())
        .unwrap_or_default()
}

/// Lee montos en formato peruano o internacional: "1.234,50", "1234.50", "S/ 89,90".
pub fn numero(t: &str) -> f64 {
    let t: String = t
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, ',' | '.' | '-'))
        .collect();
    if t.is_empty() {
        return 0.0;
    }
    let decimal_coma = t
        .rfind(',')
        .is_some_and(|i| t.len() - i - 1 <= 2 && t.rfind('.').is_none_or(|j| j < i));
    let limpio = if decimal_coma {
        t.replace('.', "").replace(',', ".")
    } else {
        t.replace(',', "")
    };
    limpio.parse().unwrap_or(0.0)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorFila {
    pub fila: usize,
    pub campo: String,
    pub mensaje: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Importacion {
    pub pedidos: Vec<Pedido>,
    pub errores: Vec<ErrorFila>,
}

/// Convierte filas en pedidos en estado borrador. `ahora` es ISO 8601.
pub fn pedidos_desde_filas(filas: &[Fila], ahora: &str) -> Importacion {
    let mut r = Importacion::default();
    let mut vistos = std::collections::HashSet::new();
    for (i, f) in filas.iter().enumerate() {
        let num_fila = i + 2; // +1 por el encabezado, +1 porque las hojas cuentan desde 1
        let codigo = tomar(f, &["codigo", "pedido", "cod", "nro pedido"]);
        if codigo.is_empty() {
            r.errores.push(ErrorFila {
                fila: num_fila,
                campo: "codigo".into(),
                mensaje: "Fila sin código de pedido: se omite.".into(),
            });
            continue;
        }
        if !vistos.insert(codigo.clone()) {
            r.errores.push(ErrorFila {
                fila: num_fila,
                campo: "codigo".into(),
                mensaje: format!("El código {codigo} se repite en la hoja: se omite esta fila."),
            });
            continue;
        }
        let total = numero(&tomar(f, &["total", "monto", "precio"]));
        let adelanto = numero(&tomar(f, &["adelanto", "pagado", "abono"]));
        let tipo_txt = tomar(f, &["tipo_documento", "tipodoc", "tipo doc"]);
        let tipo_documento = TipoDocumento::desde_texto(&tipo_txt).unwrap_or_else(|| {
            r.errores.push(ErrorFila {
                fila: num_fila,
                campo: "tipo_documento".into(),
                mensaje: format!("Tipo de documento \"{tipo_txt}\" desconocido: se usa DNI."),
            });
            TipoDocumento::Dni
        });
        let paquete_txt = tomar(f, &["paquete", "mercaderia", "tamano", "tamaño"]);
        let paquete = if paquete_txt.is_empty() {
            TipoPaquete::Otro
        } else {
            TipoPaquete::desde_texto(&paquete_txt).unwrap_or_else(|| {
                r.errores.push(ErrorFila {
                    fila: num_fila,
                    campo: "paquete".into(),
                    mensaje: format!("Paquete \"{paquete_txt}\" desconocido: se usa OTRO."),
                });
                TipoPaquete::Otro
            })
        };
        let metodo_txt = tomar(f, &["metodo_cobro", "cobro"]);
        let metodo_cobro = serde_json::from_value(serde_json::Value::String(metodo_txt.clone()))
            .unwrap_or(if adelanto > 0.0 && adelanto < total {
                MetodoCobro::AdelantoYSaldo
            } else {
                MetodoCobro::Pagado
            });
        let opt = |s: String| (!s.is_empty()).then_some(s);
        let mut pagos = Vec::new();
        if adelanto > 0.0 {
            pagos.push(Pago {
                monto: adelanto,
                fecha: ahora.into(),
                medio: MedioPago::Otro,
                referencia: Some("adelanto importado".into()),
            });
        } else if metodo_cobro == MetodoCobro::Pagado && total > 0.0 {
            pagos.push(Pago {
                monto: total,
                fecha: ahora.into(),
                medio: MedioPago::Otro,
                referencia: Some("pagado según la hoja".into()),
            });
        }
        r.pedidos.push(Pedido {
            codigo,
            destinatario: Destinatario {
                tipo_documento,
                documento: tomar(f, &["documento", "dni", "nrodoc", "nro documento", "ruc"]),
                nombre: opt(tomar(f, &["nombre", "cliente", "destinatario"])),
                celular: normalizar_celular(&tomar(
                    f,
                    &["celular", "telefono", "teléfono", "cel", "whatsapp"],
                )),
            },
            agencia_destino_id: opt(tomar(f, &["agencia_id", "idagencia", "id agencia"])),
            agencia_destino_texto: opt(tomar(f, &["agencia", "agencia_destino", "destino"])),
            paquete,
            declaracion: Declaracion::desde_texto(&tomar(
                f,
                &["declaracion", "declaración", "contenido"],
            ))
            .unwrap_or_default(),
            clave: opt(tomar(f, &["clave", "clave de recojo"])),
            total,
            metodo_cobro,
            pagos,
            guia: None,
            estado: EstadoEnvio::Borrador,
            eventos: vec![Evento {
                estado: EstadoEnvio::Borrador,
                fecha: ahora.into(),
                fuente: FuenteEvento::Importado,
                detalle: None,
            }],
            creado_en: ahora.into(),
            detalle: opt(tomar(f, &["detalle", "productos", "producto"])),
        });
    }
    r
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lee_csv_con_punto_y_coma_y_comillas() {
        let f = leer_csv("codigo;detalle\n\"A1\";\"polo; \"\"negro\"\"\nM\"\n").unwrap();
        assert_eq!(f[0]["detalle"], "polo; \"negro\"\nM");
    }

    #[test]
    fn convierte_la_hoja_de_ejemplo() {
        let r = pedidos_desde_filas(
            &leer_csv(include_str!("../../../datos/pedidos.ejemplo.csv")).unwrap(),
            "2026-12-19T08:00:00-05:00",
        );
        assert!(r.errores.is_empty(), "{:?}", r.errores);
        assert_eq!(r.pedidos.len(), 3);
        let a = &r.pedidos[0];
        assert_eq!(
            (a.codigo.as_str(), a.total, a.metodo_cobro, a.paquete),
            ("A1B2", 89.9, MetodoCobro::AdelantoYSaldo, TipoPaquete::S)
        );
        assert_eq!(r.pedidos[1].destinatario.celular, "912345678");
    }

    #[test]
    fn montos_en_formato_peruano() {
        assert_eq!(numero("1.234,50"), 1234.5);
        assert_eq!(numero("S/ 89,90"), 89.9);
        assert_eq!(numero("1,234.50"), 1234.5);
        assert_eq!(numero(""), 0.0);
    }

    #[test]
    fn avisa_codigos_repetidos_y_datos_raros() {
        let f = leer_csv("codigo,tipo_documento,paquete\nX,PASAPORTE,gigante\nX,DNI,S\n").unwrap();
        let r = pedidos_desde_filas(&f, "2026-12-19T08:00:00-05:00");
        let campos: Vec<_> = r.errores.iter().map(|e| e.campo.as_str()).collect();
        assert_eq!(campos, vec!["tipo_documento", "paquete", "codigo"]);
    }
}
