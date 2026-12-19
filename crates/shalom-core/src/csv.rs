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

fn dice_que_si(t: &str) -> bool {
    matches!(
        clave(t).as_str(),
        "si" | "pagado" | "pagada" | "pago" | "ok" | "x" | "completo" | "yes"
    )
}

/// Lee el método de cobro escrito a mano ("pagado", "adelanto", "contraentrega", "cobro seguro").
pub fn metodo_desde_texto(t: &str) -> Option<MetodoCobro> {
    let t = clave(t);
    if t.is_empty() {
        None
    } else if t.contains("seguro") {
        Some(MetodoCobro::CobroSeguro)
    } else if t.contains("contra") {
        Some(MetodoCobro::ContraentregaTienda)
    } else if t.contains("adelanto") || t.contains("saldo") {
        Some(MetodoCobro::AdelantoYSaldo)
    } else if t.starts_with("pagad") || t == "pago" || t == "pagocompleto" {
        Some(MetodoCobro::Pagado)
    } else {
        None
    }
}

/// Sin método escrito, se decide por lo que ya pagó el cliente.
/// Adelanto 0 (o vacío) con total mayor a 0 nunca se toma como pagado: la tienda
/// todavía tiene que cobrar antes de pasar la clave.
pub fn metodo_por_adelanto(total: f64, adelanto: f64) -> MetodoCobro {
    if total <= 0.0 || adelanto >= total {
        MetodoCobro::Pagado
    } else if adelanto > 0.0 {
        MetodoCobro::AdelantoYSaldo
    } else {
        MetodoCobro::ContraentregaTienda
    }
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
        let adelanto_txt = tomar(f, &["adelanto", "pagado", "abono"]);
        // Una columna "pagado" puede traer "sí" en vez de un monto.
        let adelanto = if dice_que_si(&adelanto_txt) {
            total
        } else {
            numero(&adelanto_txt)
        };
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
        let metodo_cobro = match metodo_desde_texto(&metodo_txt) {
            Some(m) => m,
            None => {
                if !metodo_txt.is_empty() {
                    r.errores.push(ErrorFila {
                        fila: num_fila,
                        campo: "metodo_cobro".into(),
                        mensaje: format!(
                            "Cobro \"{metodo_txt}\" desconocido: se decide por el adelanto."
                        ),
                    });
                }
                metodo_por_adelanto(total, adelanto)
            }
        };
        let opt = |s: String| (!s.is_empty()).then_some(s);
        let mut pagos = Vec::new();
        if metodo_cobro == MetodoCobro::Pagado && total > 0.0 {
            pagos.push(Pago {
                monto: total,
                fecha: ahora.into(),
                medio: MedioPago::Otro,
                referencia: Some("pagado según la hoja".into()),
            });
        } else if adelanto > 0.0 {
            pagos.push(Pago {
                monto: adelanto,
                fecha: ahora.into(),
                medio: MedioPago::Otro,
                referencia: Some("adelanto importado".into()),
            });
        }
        let mut documento = tomar(f, &["documento", "dni", "nrodoc", "nro documento", "ruc"]);
        // Excel borra el 0 inicial de los DNI que empiezan en 0 (01234567 → 1234567).
        if tipo_documento == TipoDocumento::Dni
            && documento.len() == 7
            && documento.bytes().all(|b| b.is_ascii_digit())
        {
            r.errores.push(ErrorFila {
                fila: num_fila,
                campo: "documento".into(),
                mensaje: format!(
                    "El DNI \"{documento}\" tenía 7 dígitos; se completó con un 0 adelante. Revísalo."
                ),
            });
            documento.insert(0, '0');
        }
        r.pedidos.push(Pedido {
            codigo,
            destinatario: Destinatario {
                tipo_documento,
                documento,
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
        // Solo avisa del DNI al que Excel le borró el 0.
        let campos: Vec<_> = r.errores.iter().map(|e| e.campo.as_str()).collect();
        assert_eq!(campos, vec!["documento"], "{:?}", r.errores);
        assert_eq!(r.pedidos.len(), 3);
        assert_eq!(r.pedidos[2].destinatario.documento, "04123456");
        assert_eq!(r.pedidos[2].metodo_cobro, MetodoCobro::ContraentregaTienda);
        let a = &r.pedidos[0];
        assert_eq!(
            (a.codigo.as_str(), a.total, a.metodo_cobro, a.paquete),
            ("A1B2", 89.9, MetodoCobro::AdelantoYSaldo, TipoPaquete::S)
        );
        assert_eq!(r.pedidos[1].destinatario.celular, "912345678");
    }

    fn cobro(fila: &str) -> (MetodoCobro, f64) {
        let f = leer_csv(&format!("codigo;total;adelanto;metodo_cobro\n{fila}\n")).unwrap();
        let p = &pedidos_desde_filas(&f, "2026-12-19T08:00:00-05:00").pedidos[0];
        (p.metodo_cobro, p.pagos.iter().map(|x| x.monto).sum())
    }

    #[test]
    fn adelanto_cero_no_es_pagado() {
        // Caso P02 de las pruebas con tiendas: total 120, adelanto 0, sin método.
        assert_eq!(cobro("P02;120;0;"), (MetodoCobro::ContraentregaTienda, 0.0));
        // Adelanto vacío: tampoco se da por pagado.
        assert_eq!(cobro("P02;120;;"), (MetodoCobro::ContraentregaTienda, 0.0));
        assert_eq!(cobro("P22;100;40;"), (MetodoCobro::AdelantoYSaldo, 40.0));
        assert_eq!(cobro("P21;45;45;"), (MetodoCobro::Pagado, 45.0));
        assert_eq!(cobro("X;45;sí;"), (MetodoCobro::Pagado, 45.0));
        // Solo con la columna de cobro diciendo "pagado" se toma como pagado.
        assert_eq!(cobro("X;45;0;Pagado"), (MetodoCobro::Pagado, 45.0));
        assert_eq!(
            cobro("X;45;0;cobro seguro"),
            (MetodoCobro::CobroSeguro, 0.0)
        );
        assert_eq!(cobro("X;0;0;"), (MetodoCobro::Pagado, 0.0));
    }

    #[test]
    fn adelanto_cero_pide_el_saldo_al_llegar() {
        use crate::mensajes::{armar_mensaje, mensaje_para_estado, TipoMensaje};
        let f =
            leer_csv("codigo;documento;clave;total;adelanto\nP02;41234567;5830;120;0\n").unwrap();
        let mut p = pedidos_desde_filas(&f, "2026-12-19T08:00:00-05:00")
            .pedidos
            .remove(0);
        p.estado = EstadoEnvio::EnDestino;
        assert_eq!(
            mensaje_para_estado(&p),
            Some(TipoMensaje::EnDestinoConSaldo)
        );
        let m = armar_mensaje(
            &p,
            TipoMensaje::EnDestino,
            None,
            &crate::Reglas::default(),
            None,
        );
        assert!(
            m.texto.contains("120.00") && !m.texto.contains("5830"),
            "{}",
            m.texto
        );
    }

    #[test]
    fn completa_el_cero_del_dni_igual_que_el_excel() {
        let f = leer_csv("codigo;documento;tipo_documento\nP02;4123456;DNI\nP09;2012345;RUC\n")
            .unwrap();
        let r = pedidos_desde_filas(&f, "2026-12-19T08:00:00-05:00");
        assert_eq!(r.pedidos[0].destinatario.documento, "04123456");
        assert_eq!(r.pedidos[1].destinatario.documento, "2012345");
        assert_eq!(r.errores.len(), 1);
        assert!(r.errores[0].mensaje.contains("se completó con un 0"));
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
