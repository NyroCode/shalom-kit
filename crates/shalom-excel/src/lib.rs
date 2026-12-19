//! # shalom-excel
//!
//! - [`leer_hoja`]: lee la hoja de pedidos que te pasa la tienda (xlsx, xls, ods o csv).
//! - [`rellenar_plantilla`]: llena la plantilla OFICIAL de carga masiva de Shalom Pro.
//!
//! Por qué rellenar la plantilla oficial en vez de inventar un Excel: el formato
//! (13 columnas, listas de validación y fórmulas que calculan medidas según
//! MERCADERIA) lo controla Shalom y cambia. La tienda descarga la plantilla desde
//! su cuenta de Shalom Pro (Registro masivo) y este módulo la llena reconociendo
//! los encabezados. Si Shalom cambia un encabezado, se agrega a [`SINONIMOS`].
//!
//! Importante:
//! - La plantilla oficial trae una fila de EJEMPLO real. Se borra: si se sube tal
//!   cual, Shalom crea un envío de verdad.
//! - Este módulo NO sube nada a Shalom. El archivo lo sube la tienda y revisa el
//!   precio en la pantalla de revisión antes de pulsar "Registrar envíos".

use std::collections::BTreeMap;
use std::io::Cursor;

use calamine::{Data, Reader};
use serde::{Deserialize, Serialize};
use shalom_core::agencias::normalizar_texto_simple;
use shalom_core::csv::{leer_csv, Fila};
use shalom_core::validar::normalizar_celular;
use shalom_core::{Agencia, Pedido};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct HojaLeida {
    pub filas: Vec<Fila>,
    /// Cosas que se corrigieron o conviene revisar (p. ej. ceros perdidos en un DNI).
    pub avisos: Vec<String>,
}

fn es_columna_documento(encabezado: &str) -> bool {
    let k = normalizar_texto_simple(encabezado).replace(' ', "");
    [
        "documento",
        "dni",
        "nrodoc",
        "nrodocumento",
        "numerodocumento",
    ]
    .contains(&k.as_str())
}

fn texto_celda(d: &Data) -> String {
    match d {
        Data::Empty => String::new(),
        Data::String(s) => s.trim().to_string(),
        // Excel guarda DNI y celulares como números: 45678912.0 debe volver a "45678912".
        Data::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", *f as i64),
        Data::Float(f) => f.to_string(),
        Data::Int(i) => i.to_string(),
        Data::Bool(b) => b.to_string(),
        Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
        Data::DateTime(dt) => dt.as_f64().to_string(),
        Data::Error(_) => String::new(),
    }
}

/// Lee la primera hoja de un Excel o un CSV. La fila de encabezados es la primera
/// que tenga al menos dos celdas con texto (así se saltan títulos de la hoja).
pub fn leer_hoja(bytes: &[u8], nombre_archivo: &str) -> Result<HojaLeida, String> {
    let nombre = nombre_archivo.to_lowercase();
    if nombre.ends_with(".csv") || nombre.ends_with(".txt") {
        let texto = String::from_utf8_lossy(bytes);
        return Ok(HojaLeida {
            filas: leer_csv(&texto)?,
            avisos: vec![],
        });
    }
    let mut libro = calamine::open_workbook_auto_from_rs(Cursor::new(bytes.to_vec()))
        .map_err(|e| format!("No pude abrir \"{nombre_archivo}\" como Excel: {e}. Prueba guardarlo como .xlsx o .csv."))?;
    let rango = libro
        .worksheet_range_at(0)
        .ok_or("El archivo no tiene hojas.")?
        .map_err(|e| format!("No pude leer la primera hoja: {e}"))?;
    let filas_crudas: Vec<Vec<String>> = rango
        .rows()
        .map(|r| r.iter().map(texto_celda).collect())
        .collect();
    let Some(i_enc) = filas_crudas
        .iter()
        .position(|f| f.iter().filter(|c| !c.is_empty()).count() >= 2)
    else {
        return Ok(HojaLeida::default());
    };
    let encabezado = &filas_crudas[i_enc];
    let mut avisos = Vec::new();
    let mut filas = Vec::new();
    for (n, cruda) in filas_crudas.iter().enumerate().skip(i_enc + 1) {
        if cruda.iter().all(String::is_empty) {
            continue;
        }
        let mut fila: Fila = BTreeMap::new();
        for (k, v) in encabezado.iter().zip(cruda) {
            if k.is_empty() {
                continue;
            }
            let mut v = v.clone();
            // Excel borra el 0 inicial de los DNI que empiezan en 0 (01234567 → 1234567).
            if es_columna_documento(k) && v.len() == 7 && v.bytes().all(|b| b.is_ascii_digit()) {
                avisos.push(format!("Fila {}: el DNI \"{v}\" tenía 7 dígitos; se completó con un 0 adelante. Revísalo.", n + 1));
                v.insert(0, '0');
            }
            fila.insert(k.clone(), v);
        }
        filas.push(fila);
    }
    Ok(HojaLeida { filas, avisos })
}

/// Campos que el kit sabe escribir en la plantilla.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CampoPlantilla {
    Documento,
    TipoDocumento,
    Nombre,
    Celular,
    Origen,
    Destino,
    Mercaderia,
    Clave,
    Declaracion,
    Cantidad,
    Referencia,
}

/// Encabezados conocidos por campo (sin tildes, minúsculas, sin espacios).
/// Ajusta aquí si Shalom cambia la plantilla.
pub const SINONIMOS: &[(CampoPlantilla, &[&str])] = &[
    (
        CampoPlantilla::Documento,
        &[
            "documento",
            "nrodocumento",
            "numerodocumento",
            "dni",
            "nrodoc",
            "documentodestinatario",
            "dnidestinatario",
        ],
    ),
    (CampoPlantilla::TipoDocumento, &["tipodocumento", "tipodoc"]),
    (
        CampoPlantilla::Nombre,
        &["nombre", "nombres", "destinatario", "nombredestinatario"],
    ),
    (
        CampoPlantilla::Celular,
        &["celular", "telefono", "cel", "celulardestinatario"],
    ),
    (
        CampoPlantilla::Origen,
        &["origen", "agenciaorigen", "sedeorigen"],
    ),
    (
        CampoPlantilla::Destino,
        &["destino", "agenciadestino", "sededestino"],
    ),
    (
        CampoPlantilla::Mercaderia,
        &["mercaderia", "tipopaquete", "paquete", "producto"],
    ),
    (
        CampoPlantilla::Clave,
        &[
            "clave",
            "clavedeseguridad",
            "claveseguridad",
            "clavederecojo",
        ],
    ),
    (
        CampoPlantilla::Declaracion,
        &["declaracion", "declaracionjurada", "contenido"],
    ),
    (
        CampoPlantilla::Cantidad,
        &["cantidad", "nrobultos", "bultos"],
    ),
    (
        CampoPlantilla::Referencia,
        &["referencia", "serie", "guia", "observacion", "nota"],
    ),
];

const REQUERIDOS: [CampoPlantilla; 3] = [
    CampoPlantilla::Documento,
    CampoPlantilla::Destino,
    CampoPlantilla::Mercaderia,
];

fn clave_encabezado(s: &str) -> String {
    normalizar_texto_simple(s).replace(' ', "")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mapeo {
    pub fila_encabezado: u32,
    pub columnas: BTreeMap<CampoPlantilla, u32>,
    /// Encabezados de la plantilla que no se reconocieron (se dejan como están).
    pub sin_reconocer: Vec<String>,
}

fn mapear_hoja(hoja: &umya_spreadsheet::Worksheet) -> Result<Mapeo, String> {
    let max_col = hoja.get_highest_column().max(1);
    for fila in 1..=10.min(hoja.get_highest_row().max(1)) {
        let textos: Vec<(u32, String)> = (1..=max_col)
            .filter_map(|c| {
                hoja.get_cell((c, fila))
                    .map(|x| (c, x.get_value().trim().to_string()))
            })
            .filter(|(_, t)| !t.is_empty())
            .collect();
        if textos.len() < 5 {
            continue;
        }
        let mut columnas = BTreeMap::new();
        let mut sin_reconocer = Vec::new();
        for (col, texto) in textos {
            let k = clave_encabezado(&texto);
            match SINONIMOS.iter().find(|(campo, nombres)| {
                nombres.contains(&k.as_str()) && !columnas.contains_key(campo)
            }) {
                Some((campo, _)) => {
                    columnas.insert(*campo, col);
                }
                None => sin_reconocer.push(texto),
            }
        }
        return Ok(Mapeo {
            fila_encabezado: fila,
            columnas,
            sin_reconocer,
        });
    }
    Err("No encontré la fila de encabezados en las primeras 10 filas. ¿Es la plantilla oficial de Shalom Pro?".into())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct OpcionesRelleno {
    /// Agencia de origen, escrita igual que en la lista de la plantilla.
    pub origen: Option<String>,
    /// Escribir el id de la agencia en vez de su nombre.
    #[serde(default)]
    pub destino_como_id: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResultadoRelleno {
    pub filas: usize,
    pub mapeo: Mapeo,
    pub advertencias: Vec<String>,
}

/// Cambia el número de fila en las referencias de una fórmula: `IF(E2="L",40,10)` → `IF(E7="L",40,10)`.
/// Solo toca referencias relativas a la fila `de` (no las que llevan `$` antes del número)
/// y no toca textos entre comillas ni nombres de funciones como `LOG10`.
pub fn mover_formula(formula: &str, de: u32, a: u32) -> String {
    let c: Vec<char> = formula.chars().collect();
    let mut out = String::with_capacity(formula.len() + 4);
    let mut i = 0;
    let mut en_texto = false;
    while i < c.len() {
        if c[i] == '"' {
            en_texto = !en_texto;
            out.push(c[i]);
            i += 1;
            continue;
        }
        let previo_ok =
            i == 0 || !(c[i - 1].is_ascii_alphanumeric() || c[i - 1] == '_' || c[i - 1] == '.');
        if !en_texto && previo_ok {
            // Intentar leer [$]LETRAS[$]DIGITOS
            let mut j = i;
            if c[j] == '$' {
                j += 1;
            }
            let ini_letras = j;
            while j < c.len() && c[j].is_ascii_uppercase() {
                j += 1;
            }
            let letras = j - ini_letras;
            let fila_absoluta = j < c.len() && c[j] == '$';
            if fila_absoluta {
                j += 1;
            }
            let ini_num = j;
            while j < c.len() && c[j].is_ascii_digit() {
                j += 1;
            }
            let sigue_ok =
                j >= c.len() || !(c[j].is_ascii_alphanumeric() || c[j] == '_' || c[j] == '(');
            if (1..=3).contains(&letras) && j > ini_num && sigue_ok {
                let num: String = c[ini_num..j].iter().collect();
                out.extend(&c[i..ini_num]);
                if !fila_absoluta && num == de.to_string() {
                    out.push_str(&a.to_string());
                } else {
                    out.push_str(&num);
                }
                i = j;
                continue;
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

/// Lee la plantilla oficial desde `plantilla` (bytes), la llena con `pedidos` y
/// devuelve los bytes del archivo nuevo. `catalogo` sirve para escribir el nombre
/// de la agencia de destino.
pub fn rellenar_plantilla(
    plantilla: &[u8],
    pedidos: &[Pedido],
    catalogo: &[Agencia],
    opciones: &OpcionesRelleno,
) -> Result<(Vec<u8>, ResultadoRelleno), String> {
    let mut libro = umya_spreadsheet::reader::xlsx::read_reader(
        Cursor::new(plantilla.to_vec()),
        true,
    )
    .map_err(|e| {
        format!("No pude abrir la plantilla: {e}. Debe ser el .xlsx que descargas de Shalom Pro.")
    })?;
    let hoja = libro
        .get_sheet_mut(&0)
        .ok_or("La plantilla no tiene hojas.")?;
    let mapeo = mapear_hoja(hoja)?;
    let faltan: Vec<_> = REQUERIDOS
        .iter()
        .filter(|c| !mapeo.columnas.contains_key(c))
        .map(|c| format!("{c:?}").to_lowercase())
        .collect();
    if !faltan.is_empty() {
        return Err(format!(
            "La plantilla no tiene columnas para: {}. Encabezados no reconocidos: {}. Agrega el encabezado a SINONIMOS en crates/shalom-excel/src/lib.rs.",
            faltan.join(", "),
            mapeo.sin_reconocer.join(" | ")
        ));
    }
    let mut advertencias = Vec::new();
    if mapeo.columnas.contains_key(&CampoPlantilla::Origen)
        && opciones.origen.as_deref().is_none_or(str::is_empty)
    {
        advertencias.push(
            "La plantilla pide agencia de origen y no la indicaste: esa columna queda vacía."
                .to_string(),
        );
    }

    let primera = mapeo.fila_encabezado + 1;
    let max_col = hoja.get_highest_column();
    let cols_campos: Vec<u32> = mapeo.columnas.values().copied().collect();
    // Fórmulas de la fila de ejemplo (p. ej. medidas según MERCADERIA) para copiarlas a cada fila.
    let formulas: Vec<(u32, String)> = (1..=max_col)
        .filter(|c| !cols_campos.contains(c))
        .filter_map(|c| {
            hoja.get_cell((c, primera))
                .filter(|x| x.is_formula())
                .map(|x| (c, x.get_formula().to_string()))
        })
        .filter(|(_, f)| !f.is_empty())
        .collect();

    // Borrar la fila de ejemplo y cualquier dato previo en las columnas que llenamos.
    let ultima = hoja.get_highest_row().max(primera);
    for f in primera..=ultima {
        for &c in &cols_campos {
            if hoja.get_cell((c, f)).is_some() {
                hoja.get_cell_mut((c, f)).set_blank();
            }
        }
    }

    for (i, p) in pedidos.iter().enumerate() {
        let fila = primera + i as u32;
        let agencia = p
            .agencia_destino_id
            .as_deref()
            .and_then(|id| catalogo.iter().find(|a| a.id == id));
        if !opciones.destino_como_id && p.agencia_destino_id.is_some() && agencia.is_none() {
            advertencias.push(format!(
                "Pedido {}: la agencia {} no está en el catálogo; se escribe el id.",
                p.codigo,
                p.agencia_destino_id.as_deref().unwrap_or("")
            ));
        }
        let destino = if opciones.destino_como_id {
            p.agencia_destino_id.clone()
        } else {
            agencia
                .map(|a| a.nombre.clone())
                .or_else(|| p.agencia_destino_id.clone())
        };
        let valores: [(CampoPlantilla, Option<String>); 11] = [
            (
                CampoPlantilla::Documento,
                Some(p.destinatario.documento.clone()),
            ),
            (
                CampoPlantilla::TipoDocumento,
                Some(p.destinatario.tipo_documento.texto().to_string()),
            ),
            (CampoPlantilla::Nombre, p.destinatario.nombre.clone()),
            (
                CampoPlantilla::Celular,
                Some(normalizar_celular(&p.destinatario.celular)),
            ),
            (CampoPlantilla::Origen, opciones.origen.clone()),
            (CampoPlantilla::Destino, destino),
            (
                CampoPlantilla::Mercaderia,
                Some(p.paquete.texto().to_string()),
            ),
            (CampoPlantilla::Clave, p.clave.clone()),
            (
                CampoPlantilla::Declaracion,
                Some(p.declaracion.texto().to_string()),
            ),
            (CampoPlantilla::Cantidad, Some("1".to_string())),
            (CampoPlantilla::Referencia, Some(p.codigo.clone())),
        ];
        for (campo, valor) in valores {
            if let (Some(&col), Some(v)) = (mapeo.columnas.get(&campo), valor) {
                let celda = hoja.get_cell_mut((col, fila));
                // Texto siempre: un DNI "01234567" no debe volverse el número 1234567.
                if campo == CampoPlantilla::Cantidad {
                    celda.set_value_number(1);
                } else {
                    celda.set_value_string(v);
                }
            }
        }
        for (col, f) in &formulas {
            hoja.get_cell_mut((*col, fila))
                .set_formula(mover_formula(f, primera, fila));
        }
    }

    let mut salida = Vec::new();
    umya_spreadsheet::writer::xlsx::write_writer(&libro, &mut salida)
        .map_err(|e| format!("No pude escribir el Excel: {e}"))?;
    Ok((
        salida,
        ResultadoRelleno {
            filas: pedidos.len(),
            mapeo,
            advertencias,
        },
    ))
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use shalom_core::{
        Declaracion, Destinatario, EstadoEnvio, MetodoCobro, TipoDocumento, TipoPaquete,
    };

    fn pedido(codigo: &str, doc: &str, agencia: &str) -> Pedido {
        Pedido {
            codigo: codigo.into(),
            destinatario: Destinatario {
                tipo_documento: TipoDocumento::Dni,
                documento: doc.into(),
                nombre: Some("Rosa".into()),
                celular: "987654321".into(),
            },
            agencia_destino_id: Some(agencia.into()),
            agencia_destino_texto: None,
            paquete: TipoPaquete::S,
            declaracion: Declaracion::Ropa,
            clave: Some("9812".into()),
            total: 50.0,
            metodo_cobro: MetodoCobro::Pagado,
            pagos: vec![],
            guia: None,
            estado: EstadoEnvio::Listo,
            eventos: vec![],
            creado_en: String::new(),
            detalle: None,
        }
    }

    /// Plantilla falsa con la forma de la oficial: encabezados, una fila de ejemplo y fórmulas.
    fn plantilla_falsa() -> Vec<u8> {
        let mut libro = umya_spreadsheet::new_file();
        let h = libro.get_sheet_mut(&0).unwrap();
        for (i, t) in [
            "DOCUMENTO",
            "CELULAR",
            "ORIGEN",
            "DESTINO",
            "MERCADERIA",
            "CLAVE",
            "DECLARACION JURADA",
            "ALTO",
            "PESO",
        ]
        .iter()
        .enumerate()
        {
            h.get_cell_mut((i as u32 + 1, 1)).set_value_string(*t);
        }
        for (i, t) in [
            "11111111",
            "900000000",
            "AREQUIPA ZAMACOLA",
            "JAEN",
            "PAQUETE L",
            "2580",
            "Ropa",
        ]
        .iter()
        .enumerate()
        {
            h.get_cell_mut((i as u32 + 1, 2)).set_value_string(*t);
        }
        h.get_cell_mut((8, 2))
            .set_formula("IF(E2=\"PAQUETE L\",40,10)");
        h.get_cell_mut((9, 2))
            .set_formula("IF($E2=\"PAQUETE L\",5,1)+LOG10(100)");
        let mut v = Vec::new();
        umya_spreadsheet::writer::xlsx::write_writer(&libro, &mut v).unwrap();
        v
    }

    fn leer(bytes: &[u8]) -> umya_spreadsheet::Spreadsheet {
        umya_spreadsheet::reader::xlsx::read_reader(Cursor::new(bytes.to_vec()), true).unwrap()
    }

    #[test]
    fn rellena_borra_ejemplo_y_copia_formulas() {
        let catalogo = vec![Agencia {
            id: "EJ-001".into(),
            nombre: "Cerro Colorado".into(),
            departamento: String::new(),
            provincia: String::new(),
            distrito: String::new(),
            direccion: None,
            lat: None,
            lng: None,
            recibe: None,
        }];
        let pedidos = vec![
            pedido("A", "01234567", "EJ-001"),
            pedido("B", "41234567", "EJ-004"),
        ];
        let (bytes, r) = rellenar_plantilla(
            &plantilla_falsa(),
            &pedidos,
            &catalogo,
            &OpcionesRelleno {
                origen: Some("AREQUIPA ZAMACOLA".into()),
                destino_como_id: false,
            },
        )
        .unwrap();
        let libro = leer(&bytes);
        let h = libro.get_sheet(&0).unwrap();
        assert_eq!(h.get_value((1, 2)), "01234567"); // el ejemplo ya no está y el 0 inicial se conserva
        assert_eq!(h.get_value((4, 2)), "Cerro Colorado");
        assert_eq!(h.get_value((4, 3)), "EJ-004");
        assert_eq!(
            h.get_cell((8, 3)).unwrap().get_formula(),
            "IF(E3=\"PAQUETE L\",40,10)"
        );
        assert_eq!(
            h.get_cell((9, 3)).unwrap().get_formula(),
            "IF($E3=\"PAQUETE L\",5,1)+LOG10(100)"
        );
        assert_eq!(r.filas, 2);
        assert!(r.advertencias.iter().any(|a| a.contains("EJ-004")));
    }

    #[test]
    fn explica_que_columna_falta() {
        let mut libro = umya_spreadsheet::new_file();
        let h = libro.get_sheet_mut(&0).unwrap();
        for (i, t) in ["A", "B", "C", "D", "E"].iter().enumerate() {
            h.get_cell_mut((i as u32 + 1, 1)).set_value_string(*t);
        }
        let mut v = Vec::new();
        umya_spreadsheet::writer::xlsx::write_writer(&libro, &mut v).unwrap();
        let e = rellenar_plantilla(
            &v,
            &[pedido("A", "45678912", "X")],
            &[],
            &OpcionesRelleno::default(),
        )
        .unwrap_err();
        assert!(e.contains("documento, destino, mercaderia"), "{e}");
    }

    #[test]
    fn lee_excel_de_pedidos_con_titulo_y_dni_numerico() {
        let mut libro = umya_spreadsheet::new_file();
        let h = libro.get_sheet_mut(&0).unwrap();
        h.get_cell_mut((1, 1))
            .set_value_string("Pedidos de diciembre");
        for (i, t) in ["codigo", "DNI", "celular", "total"].iter().enumerate() {
            h.get_cell_mut((i as u32 + 1, 2)).set_value_string(*t);
        }
        h.get_cell_mut((1, 3)).set_value_string("A1");
        h.get_cell_mut((2, 3)).set_value_number(1234567);
        h.get_cell_mut((3, 3)).set_value_number(987654321);
        h.get_cell_mut((4, 3)).set_value_number(89.9);
        let mut v = Vec::new();
        umya_spreadsheet::writer::xlsx::write_writer(&libro, &mut v).unwrap();
        let hoja = leer_hoja(&v, "pedidos.xlsx").unwrap();
        assert_eq!(hoja.filas.len(), 1);
        assert_eq!(hoja.filas[0]["DNI"], "01234567");
        assert_eq!(hoja.filas[0]["celular"], "987654321");
        assert_eq!(hoja.filas[0]["total"], "89.9");
        assert_eq!(hoja.avisos.len(), 1);
    }

    #[test]
    fn mueve_solo_referencias_relativas() {
        assert_eq!(mover_formula("SUM(A2:B2)*$C$2", 2, 9), "SUM(A9:B9)*$C$2");
        assert_eq!(
            mover_formula("IF(E2=\"E2\",1,0)", 2, 5),
            "IF(E5=\"E2\",1,0)"
        );
        assert_eq!(mover_formula("E22+E2", 2, 3), "E22+E3");
    }
}
