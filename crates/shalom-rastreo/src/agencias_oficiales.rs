//! El catálogo oficial de agencias, leído de la página pública de Shalom
//! (<https://shalom.com.pe/agencias>): busca cada departamento y anota lo que muestra.
//! No inicia sesión ni usa la API interna de Shalom.
//!
//! La página da nombre, dirección y tipo de agencia. La provincia y el distrito se sacan
//! de la dirección con el ubigeo del INEI (`datos/ubigeo-inei.csv`), y la ubicación en el
//! mapa es la de la capital de ese distrito: aproximada, sirve para "las más cercanas".

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use shalom_core::agencias::normalizar_texto_simple;
use shalom_core::ubigeo::{leer_ubigeo, ubicar_direccion, Distrito, DEPARTAMENTOS};
use shalom_core::Agencia;

use crate::navegador::{evaluar_async, js, Navegador, OpcionesNavegador, AYUDA_JS};

pub const URL_AGENCIAS: &str = "https://shalom.com.pe/agencias";
pub const UBIGEO_INEI: &str = include_str!("../../../datos/ubigeo-inei.csv");

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilaAgencia {
    pub nombre: String,
    pub direccion: String,
    #[serde(default)]
    pub tipo: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogoOficial {
    pub agencias: Vec<Agencia>,
    pub total: usize,
    /// Agencias a las que no se les encontró distrito en la dirección.
    pub sin_distrito: usize,
    pub consultado_en: String,
}

#[derive(Debug, Clone)]
pub struct OpcionesAgencias {
    pub navegador: OpcionesNavegador,
    pub url: String,
    pub timeout_por_busqueda: Duration,
    /// Departamentos a buscar. Vacío = los 25.
    pub departamentos: Vec<String>,
}

impl Default for OpcionesAgencias {
    fn default() -> Self {
        Self {
            navegador: OpcionesNavegador::desde_entorno(),
            url: std::env::var("SHALOM_URL_AGENCIAS").unwrap_or_else(|_| URL_AGENCIAS.into()),
            timeout_por_busqueda: Duration::from_secs(20),
            departamentos: Vec::new(),
        }
    }
}

/// Escribe un texto en el buscador, pulsa «Ver todo» si aparece y lee la lista.
const SCRIPT_BUSCAR: &str = r#"
let campo = null;
for (let i = 0; i < 40 && !campo; i += 1) { campo = [...document.querySelectorAll('input')].find((e) => /departamento|provincia|distrito/.test(norm(e.placeholder))); if (!campo) await dormir(300); }
if (!campo) return JSON.stringify({ fase: 'error', mensaje: 'No encontré el buscador de agencias: Shalom cambió su página.' });
campo.focus(); poner(campo, ''); await dormir(300); poner(campo, __TEXTO__);
const filas = () => [...document.querySelectorAll('div.flex.flex-row.py-4')].filter((f) => f.querySelector('p'));
let antes = -1;
for (let i = 0; i < 20; i += 1) { await dormir(300); const n = filas().length; if (n > 0 && n === antes) break; antes = n; }
const todo = [...document.querySelectorAll('body *')].find((e) => e.children.length === 0 && norm(e.textContent) === 'ver todo');
if (todo) { todo.click(); antes = -1; for (let i = 0; i < 20; i += 1) { await dormir(300); const n = filas().length; if (n === antes) break; antes = n; } }
const out = filas().map((f) => {
  const ps = [...f.querySelectorAll('p')].map(texto).filter(Boolean);
  const tipo = texto(f.querySelector('.text-red-shalom'));
  return { nombre: ps[0] || '', direccion: ps[1] || '', tipo };
}).filter((a) => a.nombre);
return JSON.stringify({ fase: 'listo', agencias: out });
"#;

#[derive(Deserialize)]
struct Lectura {
    fase: String,
    #[serde(default)]
    mensaje: String,
    #[serde(default)]
    agencias: Vec<FilaAgencia>,
}

pub fn script_buscar(texto: &str) -> String {
    format!(
        "{AYUDA_JS}\n{}",
        SCRIPT_BUSCAR.replace("__TEXTO__", &js(texto))
    )
}

/// Un id estable para la agencia: el slug de su nombre y su departamento.
pub fn id_agencia(departamento: &str, nombre: &str) -> String {
    let slug = |t: &str| normalizar_texto_simple(t).replace(' ', "-");
    format!("{}-{}", slug(departamento), slug(nombre))
}

/// Convierte lo leído por departamento en agencias del kit. Una agencia que sale en dos
/// búsquedas se queda con el departamento que su dirección nombra (o el primero).
pub fn armar_catalogo(
    por_departamento: &[(String, Vec<FilaAgencia>)],
    distritos: &[Distrito],
) -> Vec<Agencia> {
    let mut vistas: BTreeMap<String, Agencia> = BTreeMap::new();
    for (dep, filas) in por_departamento {
        for f in filas {
            let clave = normalizar_texto_simple(&format!("{} {}", f.nombre, f.direccion));
            let lugar = ubicar_direccion(distritos, dep, &f.direccion);
            let nombra_dep =
                normalizar_texto_simple(&f.direccion).contains(&normalizar_texto_simple(dep));
            if let Some(ya) = vistas.get(&clave) {
                // Ya estaba: solo se cambia si este departamento encaja mejor.
                let ya_encaja = !ya.distrito.is_empty();
                if ya_encaja || (!nombra_dep && lugar.is_none()) {
                    continue;
                }
            }
            vistas.insert(
                clave,
                Agencia {
                    id: id_agencia(dep, &f.nombre),
                    nombre: f.nombre.clone(),
                    departamento: dep.clone(),
                    provincia: lugar.map(|l| l.provincia.clone()).unwrap_or_default(),
                    distrito: lugar.map(|l| l.distrito.clone()).unwrap_or_default(),
                    direccion: Some(f.direccion.clone()).filter(|d| !d.is_empty()),
                    lat: lugar.and_then(|l| l.lat),
                    lng: lugar.and_then(|l| l.lng),
                    recibe: None,
                },
            );
        }
    }
    let mut out: Vec<Agencia> = vistas.into_values().collect();
    // Ids únicos aunque dos agencias se llamen igual en el mismo departamento.
    let mut usados: BTreeMap<String, usize> = BTreeMap::new();
    for a in &mut out {
        let n = usados.entry(a.id.clone()).or_insert(0);
        *n += 1;
        if *n > 1 {
            a.id = format!("{}-{}", a.id, n);
        }
    }
    out.sort_by(|a, b| (&a.departamento, &a.nombre).cmp(&(&b.departamento, &b.nombre)));
    out
}

/// Lee el catálogo oficial completo (o solo los departamentos pedidos).
pub async fn agencias_oficiales(op: &OpcionesAgencias) -> Result<CatalogoOficial, String> {
    let departamentos: Vec<String> = if op.departamentos.is_empty() {
        DEPARTAMENTOS.iter().map(|d| d.to_string()).collect()
    } else {
        op.departamentos
            .iter()
            .map(|d| {
                shalom_core::ubigeo::departamento_oficial(d)
                    .map(str::to_string)
                    .ok_or_else(|| format!("«{d}» no es un departamento del Perú."))
            })
            .collect::<Result<_, _>>()?
    };
    let nav = Navegador::abrir(&op.navegador).await?;
    let r = async {
        let pagina = nav.pagina(&op.url).await?;
        let mut leidas = Vec::new();
        for dep in &departamentos {
            let l: Lectura = tokio::time::timeout(
                op.timeout_por_busqueda,
                evaluar_async(&pagina, &script_buscar(dep)),
            )
            .await
            .map_err(|_| format!("La página de agencias tardó demasiado con {dep}."))??;
            if l.fase != "listo" {
                return Err(l.mensaje);
            }
            leidas.push((dep.clone(), l.agencias));
        }
        Ok(leidas)
    }
    .await;
    nav.cerrar().await;
    let leidas = r?;
    let agencias = armar_catalogo(&leidas, &leer_ubigeo(UBIGEO_INEI));
    if agencias.is_empty() {
        return Err(
            "La página de agencias no mostró ninguna agencia: Shalom cambió su página.".into(),
        );
    }
    Ok(CatalogoOficial {
        total: agencias.len(),
        sin_distrito: agencias.iter().filter(|a| a.distrito.is_empty()).count(),
        agencias,
        consultado_en: crate::ahora(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fila(n: &str, d: &str) -> FilaAgencia {
        FilaAgencia {
            nombre: n.into(),
            direccion: d.into(),
            tipo: "Micro".into(),
        }
    }

    #[test]
    fn arma_el_catalogo_con_distrito_y_sin_repetir() {
        let distritos = leer_ubigeo(UBIGEO_INEI);
        let leidas = vec![
            (
                "Arequipa".to_string(),
                vec![
                    fila(
                        "Zamacola",
                        "Calle Yavarí 507 B - Zamacola - Cerro Colorado – Arequipa",
                    ),
                    fila(
                        "Plaza La Tomilla",
                        "Av. Ramón Castilla N° 1000 - B La Tomilla Cayma",
                    ),
                ],
            ),
            (
                "Lima".to_string(),
                // Sale también al buscar Lima porque la dirección dice "Av. Lima": no se mueve.
                vec![fila(
                    "Zamacola",
                    "Calle Yavarí 507 B - Zamacola - Cerro Colorado – Arequipa",
                )],
            ),
        ];
        let c = armar_catalogo(&leidas, &distritos);
        assert_eq!(c.len(), 2);
        let z = c.iter().find(|a| a.nombre == "Zamacola").unwrap();
        assert_eq!(z.departamento, "Arequipa");
        assert_eq!(z.distrito, "Cerro Colorado");
        assert_eq!(z.id, "arequipa-zamacola");
        assert!(z.lat.is_some());
        let t = c.iter().find(|a| a.nombre == "Plaza La Tomilla").unwrap();
        assert_eq!(t.distrito, "Cayma");
    }
}
