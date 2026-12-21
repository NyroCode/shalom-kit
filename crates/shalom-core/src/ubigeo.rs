//! Departamentos, provincias y distritos del Perú (códigos del INEI) y cómo ubicar una
//! dirección escrita a mano.
//!
//! Los datos vienen de `datos/ubigeo-inei.csv` (ver NOTICE). Esta parte no los trae
//! incluidos: recibe el texto del CSV, así el asistente web no carga 100 KB que no usa.

use serde::{Deserialize, Serialize};

use crate::agencias::normalizar_texto_simple;

/// Los 25 departamentos (Callao incluido), como los escribe el INEI.
pub const DEPARTAMENTOS: [&str; 25] = [
    "Amazonas",
    "Áncash",
    "Apurímac",
    "Arequipa",
    "Ayacucho",
    "Cajamarca",
    "Callao",
    "Cusco",
    "Huancavelica",
    "Huánuco",
    "Ica",
    "Junín",
    "La Libertad",
    "Lambayeque",
    "Lima",
    "Loreto",
    "Madre de Dios",
    "Moquegua",
    "Pasco",
    "Piura",
    "Puno",
    "San Martín",
    "Tacna",
    "Tumbes",
    "Ucayali",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Distrito {
    pub ubigeo: String,
    pub departamento: String,
    pub provincia: String,
    pub distrito: String,
    /// Capital del distrito: sirve para ubicar en el mapa de forma aproximada.
    pub lat: Option<f64>,
    pub lng: Option<f64>,
}

/// Lee el CSV `ubigeo,departamento,provincia,distrito,lat,lng`.
pub fn leer_ubigeo(texto: &str) -> Vec<Distrito> {
    texto
        .lines()
        .skip(1)
        .filter_map(|l| {
            let c: Vec<&str> = l.split(',').collect();
            if c.len() < 6 || c[0].len() != 6 {
                return None;
            }
            Some(Distrito {
                ubigeo: c[0].into(),
                departamento: titulo(c[1]),
                provincia: titulo(c[2]),
                distrito: titulo(c[3]),
                lat: c[4].trim().parse().ok(),
                lng: c[5].trim().parse().ok(),
            })
        })
        .collect()
}

/// "CERRO COLORADO" → "Cerro Colorado"; "LA JOYA DE LOS ANDES" → "La Joya de los Andes".
fn titulo(t: &str) -> String {
    let menores = ["de", "del", "la", "las", "los", "el", "y"];
    t.trim()
        .to_lowercase()
        .split_whitespace()
        .enumerate()
        .map(|(i, p)| {
            if i > 0 && menores.contains(&p) {
                p.to_string()
            } else {
                let mut cs = p.chars();
                match cs.next() {
                    Some(c) => c.to_uppercase().chain(cs).collect(),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// El departamento del INEI que corresponde a un texto ("arequipa", "ANCASH", "Áncash").
pub fn departamento_oficial(texto: &str) -> Option<&'static str> {
    let t = normalizar_texto_simple(texto);
    DEPARTAMENTOS
        .iter()
        .copied()
        .find(|d| normalizar_texto_simple(d) == t)
}

fn contiene_palabras(texto: &str, frase: &str) -> bool {
    !frase.is_empty() && format!(" {texto} ").contains(&format!(" {frase} "))
}

/// Busca en una dirección escrita a mano el distrito al que pertenece, dentro del
/// departamento dado. Gana el nombre de distrito más largo que aparezca entero; si
/// empata, el que además nombra su provincia. Si no aparece ninguno, `None`.
///
/// Ejemplo: "Calle Yavarí 507 B - Zamacola - Cerro Colorado – Arequipa" → Cerro Colorado.
pub fn ubicar_direccion<'a>(
    distritos: &'a [Distrito],
    departamento: &str,
    direccion: &str,
) -> Option<&'a Distrito> {
    let dep = normalizar_texto_simple(departamento);
    let dir = normalizar_texto_simple(direccion);
    distritos
        .iter()
        .filter(|d| normalizar_texto_simple(&d.departamento) == dep)
        .filter_map(|d| {
            let nombre = normalizar_texto_simple(&d.distrito);
            if !contiene_palabras(&dir, &nombre) {
                return None;
            }
            let provincia = normalizar_texto_simple(&d.provincia);
            let con_provincia = provincia != nombre && contiene_palabras(&dir, &provincia);
            // El distrito que se llama igual que su provincia (el "cercado") solo gana si no
            // hay otro: "Cerro Colorado – Arequipa" es Cerro Colorado, no Arequipa.
            let cercado = provincia == nombre;
            Some((nombre.len(), con_provincia, !cercado, d))
        })
        .max_by_key(|(largo, con_provincia, no_cercado, _)| (*no_cercado, *largo, *con_provincia))
        .map(|(_, _, _, d)| d)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CSV: &str = "ubigeo,departamento,provincia,distrito,lat,lng
040101,AREQUIPA,AREQUIPA,AREQUIPA,-16.39889,-71.53500
040103,AREQUIPA,AREQUIPA,CAYMA,-16.36667,-71.55000
040104,AREQUIPA,AREQUIPA,CERRO COLORADO,-16.37722,-71.56083
040126,AREQUIPA,AREQUIPA,LA JOYA,-16.42278,-71.82139
150101,LIMA,LIMA,LIMA,-12.04639,-77.04278
150110,LIMA,LIMA,COMAS,-11.95750,-77.04917
070101,CALLAO,CALLAO,CALLAO,-12.06306,-77.14694";

    #[test]
    fn lee_el_csv_y_pone_mayusculas_bonitas() {
        let d = leer_ubigeo(CSV);
        assert_eq!(d.len(), 7);
        assert_eq!(d[2].distrito, "Cerro Colorado");
        assert_eq!(d[3].distrito, "La Joya");
        assert_eq!(d[2].lat, Some(-16.37722));
    }

    #[test]
    fn ubica_el_distrito_de_una_direccion() {
        let d = leer_ubigeo(CSV);
        let u = ubicar_direccion(
            &d,
            "Arequipa",
            "Calle Yavarí 507 B - Zamacola - Cerro Colorado – Arequipa",
        )
        .unwrap();
        assert_eq!(u.distrito, "Cerro Colorado");
        let u = ubicar_direccion(&d, "arequipa", "Av. Parra 379 - Arequipa").unwrap();
        assert_eq!(u.distrito, "Arequipa");
        let u = ubicar_direccion(&d, "Lima", "Av. Túpac Amaru 4500, Comas").unwrap();
        assert_eq!(u.distrito, "Comas");
        assert!(ubicar_direccion(&d, "Lima", "Av. Parra 379 - Arequipa").is_none());
    }

    #[test]
    fn reconoce_departamentos_con_y_sin_tilde() {
        assert_eq!(departamento_oficial("ANCASH"), Some("Áncash"));
        assert_eq!(departamento_oficial("la libertad"), Some("La Libertad"));
        assert_eq!(departamento_oficial("Narnia"), None);
    }

    #[test]
    fn el_archivo_del_repo_tiene_todo_el_peru() {
        let d = leer_ubigeo(include_str!("../../../datos/ubigeo-inei.csv"));
        assert!(d.len() > 1800, "{}", d.len());
        for dep in DEPARTAMENTOS {
            assert!(
                d.iter()
                    .any(|x| normalizar_texto_simple(&x.departamento)
                        == normalizar_texto_simple(dep)),
                "falta {dep}"
            );
        }
    }
}
