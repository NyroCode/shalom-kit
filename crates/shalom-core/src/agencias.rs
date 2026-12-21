//! Catálogo de agencias: buscar por lo que escribió el cliente o por cercanía.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

use crate::tipos::Agencia;

const RELLENO: &[&str] = &[
    "shalom", "agencia", "agencias", "sede", "de", "del", "la", "el", "en", "av", "avenida", "jr",
    "calle", "por", "favor",
];

/// Minúsculas y sin tildes. No quita palabras.
pub fn normalizar_texto_simple(texto: &str) -> String {
    let mut s = String::with_capacity(texto.len());
    for c in texto.chars() {
        let c = match c {
            'á' | 'à' | 'ä' | 'â' | 'Á' | 'À' | 'Ä' | 'Â' => 'a',
            'é' | 'è' | 'ë' | 'ê' | 'É' | 'È' | 'Ë' | 'Ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' | 'Í' | 'Ì' | 'Ï' | 'Î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'Ó' | 'Ò' | 'Ö' | 'Ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' | 'Ú' | 'Ù' | 'Ü' | 'Û' => 'u',
            'Ñ' => 'ñ',
            otro => otro.to_lowercase().next().unwrap_or(otro),
        };
        s.push(if c.is_alphanumeric() || c == ' ' {
            c
        } else {
            ' '
        });
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Minúsculas, sin tildes, sin signos y sin palabras de relleno ("shalom", "agencia", "de"...).
pub fn normalizar_texto(texto: &str) -> String {
    normalizar_texto_simple(texto)
        .split(' ')
        .filter(|t| !t.is_empty() && !RELLENO.contains(t))
        .collect::<Vec<_>>()
        .join(" ")
}

fn tokens(texto: &str) -> Vec<String> {
    normalizar_texto(texto)
        .split(' ')
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Coincidencia {
    pub agencia: Agencia,
    /// 0 a 1: qué tanto se parece el texto a la agencia.
    pub puntaje: f64,
}

/// Busca agencias por lo que escribió el cliente ("shalom cerro colorado aqp").
/// Devuelve las mejores primero. Nunca elige sola: si hay empate, decide la tienda.
pub fn buscar_agencias(catalogo: &[Agencia], texto: &str, max: usize) -> Vec<Coincidencia> {
    buscar(catalogo, texto, max, false)
}

/// Como `buscar_agencias`, pero también mira las agencias que hoy no reciben envíos,
/// para poder decirle a la tienda por qué no se eligió ninguna.
pub fn buscar_incluyendo_cerradas(
    catalogo: &[Agencia],
    texto: &str,
    max: usize,
) -> Vec<Coincidencia> {
    buscar(catalogo, texto, max, true)
}

fn buscar(catalogo: &[Agencia], texto: &str, max: usize, cerradas: bool) -> Vec<Coincidencia> {
    let buscados = tokens(texto);
    if buscados.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<Coincidencia> = catalogo
        .iter()
        .filter(|a| cerradas || a.recibe != Some(false))
        .filter_map(|a| {
            let nombre: HashSet<String> = tokens(&a.nombre).into_iter().collect();
            let lugar: HashSet<String> = [&a.distrito, &a.provincia, &a.departamento]
                .iter()
                .flat_map(|x| tokens(x))
                .collect();
            let direccion: HashSet<String> = tokens(a.direccion.as_deref().unwrap_or(""))
                .into_iter()
                .collect();
            let mut puntos = 0.0;
            for t in &buscados {
                if nombre.contains(t) {
                    puntos += 1.0;
                } else if lugar.contains(t) {
                    puntos += 0.8;
                } else if direccion.contains(t) {
                    puntos += 0.5;
                } else if nombre.iter().chain(&lugar).any(|x| {
                    x.len() > 3
                        && t.len() > 3
                        && (x.starts_with(t.as_str()) || t.starts_with(x.as_str()))
                }) {
                    puntos += 0.4;
                }
            }
            let puntaje = (puntos / buscados.len() as f64 * 100.0).round() / 100.0;
            (puntaje > 0.0).then(|| Coincidencia {
                agencia: a.clone(),
                puntaje,
            })
        })
        .collect();
    out.sort_by(|a, b| {
        b.puntaje
            .total_cmp(&a.puntaje)
            .then_with(|| a.agencia.nombre.cmp(&b.agencia.nombre))
    });
    // La misma agencia puede venir dos veces en un catálogo armado a mano: se lista una vez.
    let mut vistas = HashSet::new();
    out.retain(|c| {
        vistas.insert(c.agencia.id.clone())
            && vistas.insert(format!(
                "~{}|{}",
                normalizar_texto_simple(&c.agencia.nombre),
                normalizar_texto_simple(&c.agencia.distrito)
            ))
    });
    out.truncate(max);
    out
}

/// Distancia en km entre dos puntos (fórmula de haversine).
pub fn distancia_km(lat1: f64, lng1: f64, lat2: f64, lng2: f64) -> f64 {
    let (d_lat, d_lng) = ((lat2 - lat1).to_radians(), (lng2 - lng1).to_radians());
    let a = (d_lat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (d_lng / 2.0).sin().powi(2);
    6371.0 * 2.0 * a.sqrt().asin()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cercana {
    pub agencia: Agencia,
    pub km: f64,
}

/// Agencias que reciben envíos, de la más cercana a la más lejana.
pub fn agencias_cercanas(catalogo: &[Agencia], lat: f64, lng: f64, max: usize) -> Vec<Cercana> {
    let mut out: Vec<Cercana> = catalogo
        .iter()
        .filter(|a| a.recibe != Some(false))
        .filter_map(|a| {
            Some(Cercana {
                agencia: a.clone(),
                km: (distancia_km(lat, lng, a.lat?, a.lng?) * 10.0).round() / 10.0,
            })
        })
        .collect();
    out.sort_by(|a, b| a.km.total_cmp(&b.km));
    out.truncate(max);
    out
}

fn clave_normal(k: &str) -> String {
    normalizar_texto_simple(k).replace(' ', "_")
}

fn como_texto(v: &Value) -> Option<String> {
    let s = match v {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => return None,
    };
    (!s.is_empty()).then_some(s)
}

/// Lee un catálogo desde filas sueltas (CSV o JSON exportado). Acepta encabezados
/// con o sin tildes y en mayúsculas. Descarta filas sin id o sin nombre.
pub fn catalogo_desde_filas(filas: &[serde_json::Map<String, Value>]) -> Vec<Agencia> {
    let mut ids = HashSet::new();
    filas
        .iter()
        .filter_map(|f| {
            let campo = |nombres: &[&str]| -> Option<String> {
                f.iter()
                    .find(|(k, _)| nombres.contains(&clave_normal(k).as_str()))
                    .and_then(|(_, v)| como_texto(v))
            };
            let num = |nombres: &[&str]| {
                campo(nombres).and_then(|s| s.replace(',', ".").parse::<f64>().ok())
            };
            let recibe = campo(&["recibe", "recibe_envios"])
                .map(|r| !matches!(r.to_lowercase().as_str(), "no" | "false" | "0"));
            Some(Agencia {
                id: campo(&["id", "ter_id", "codigo"])?,
                nombre: campo(&["nombre", "agencia", "name"])?,
                departamento: campo(&["departamento"]).unwrap_or_default(),
                provincia: campo(&["provincia"]).unwrap_or_default(),
                distrito: campo(&["distrito"]).unwrap_or_default(),
                direccion: campo(&["direccion"]),
                lat: num(&["lat", "latitud"]),
                lng: num(&["lng", "lon", "longitud"]),
                recibe,
            })
        })
        // Un id repetido se queda con la primera fila.
        .filter(|a| ids.insert(a.id.clone()))
        .collect()
}

/// Lee un catálogo desde texto JSON (lista de objetos) o CSV.
pub fn catalogo_desde_texto(texto: &str) -> Result<Vec<Agencia>, String> {
    let t = texto.trim_start_matches('\u{feff}').trim_start();
    let filas: Vec<serde_json::Map<String, Value>> = if t.starts_with('[') {
        serde_json::from_str(t).map_err(|e| format!("El JSON de agencias no se pudo leer: {e}"))?
    } else {
        crate::csv::leer_csv(t)?
            .into_iter()
            .map(|f| f.into_iter().map(|(k, v)| (k, Value::String(v))).collect())
            .collect()
    };
    Ok(catalogo_desde_filas(&filas))
}

/// Departamentos, provincias y distritos que tienen agencias en el catálogo.
/// `{departamento: {provincia: [distritos]}}`, ordenado.
pub fn ubigeo(
    catalogo: &[Agencia],
) -> std::collections::BTreeMap<String, std::collections::BTreeMap<String, Vec<String>>> {
    let mut out: std::collections::BTreeMap<
        String,
        std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    > = Default::default();
    for a in catalogo.iter().filter(|a| a.recibe != Some(false)) {
        if a.departamento.trim().is_empty() {
            continue;
        }
        out.entry(a.departamento.trim().to_string())
            .or_default()
            .entry(a.provincia.trim().to_string())
            .or_default()
            .insert(a.distrito.trim().to_string());
    }
    out.into_iter()
        .map(|(d, provs)| {
            (
                d,
                provs
                    .into_iter()
                    .map(|(p, dists)| (p, dists.into_iter().filter(|x| !x.is_empty()).collect()))
                    .collect(),
            )
        })
        .collect()
}

/// Agencias que reciben envíos en un lugar. Lo que venga vacío no filtra.
/// Compara sin tildes ni mayúsculas.
pub fn agencias_en<'a>(
    catalogo: &'a [Agencia],
    departamento: &str,
    provincia: &str,
    distrito: &str,
) -> Vec<&'a Agencia> {
    let igual = |a: &str, b: &str| {
        b.trim().is_empty() || normalizar_texto_simple(a) == normalizar_texto_simple(b)
    };
    let mut v: Vec<&Agencia> = catalogo
        .iter()
        .filter(|a| a.recibe != Some(false))
        .filter(|a| {
            igual(&a.departamento, departamento)
                && igual(&a.provincia, provincia)
                && igual(&a.distrito, distrito)
        })
        .collect();
    v.sort_by(|a, b| a.nombre.cmp(&b.nombre));
    v
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::prueba::catalogo;

    #[test]
    fn arma_el_ubigeo_y_filtra_por_lugar() {
        let cat = catalogo();
        let u = ubigeo(&cat);
        // EJ-005 (Cusco) no recibe envíos: no aparece.
        assert!(!u.contains_key("Cusco"));
        assert_eq!(u["Arequipa"]["Arequipa"], vec!["Cayma", "Cerro Colorado"]);
        let cc = agencias_en(&cat, "AREQUIPA", "", "cerro colorado");
        assert_eq!(cc.len(), 2);
        assert_eq!(agencias_en(&cat, "Lima", "", "").len(), 1);
        assert_eq!(agencias_en(&cat, "Cusco", "", "").len(), 0);
    }

    #[test]
    fn normaliza_texto_del_cliente() {
        assert_eq!(
            normalizar_texto("Shalom de ZAMÁCOLA, por favor"),
            "zamacola"
        );
    }

    #[test]
    fn encuentra_por_texto() {
        assert_eq!(
            buscar_agencias(&catalogo(), "shalom zamacola", 5)[0]
                .agencia
                .id,
            "EJ-002"
        );
    }

    #[test]
    fn no_sugiere_las_que_no_reciben() {
        assert!(buscar_agencias(&catalogo(), "wanchaq cusco", 5).is_empty());
    }

    #[test]
    fn ordena_por_cercania() {
        let r = agencias_cercanas(&catalogo(), -16.39, -71.546, 2);
        assert_eq!(r[0].agencia.id, "EJ-003");
        assert_eq!(r.len(), 2);
    }

    #[test]
    fn lee_encabezados_distintos() {
        let filas: Vec<serde_json::Map<String, Value>> = serde_json::from_str(
            r#"[{"TER_ID": 9, "Agencia": "X", "Latitud": "-12", "Longitud": "-77", "Recibe envíos": "No"}, {"nombre": "sin id"}]"#,
        )
        .unwrap();
        let c = catalogo_desde_filas(&filas);
        assert_eq!(c.len(), 1);
        assert_eq!(
            (c[0].id.as_str(), c[0].lat, c[0].recibe),
            ("9", Some(-12.0), Some(false))
        );
    }

    #[test]
    fn lee_catalogo_csv() {
        let c = catalogo_desde_texto("id;nombre;distrito\nA;Agencia A;Cayma\n").unwrap();
        assert_eq!(c[0].distrito, "Cayma");
    }
}
