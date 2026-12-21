//! La tarifa real de Shalom, leída de su calculadora pública
//! (<https://shalom.com.pe/tarifas>), como la vería una persona. No inicia sesión.
//!
//! Todo lo que depende del HTML de Shalom está en los scripts de este archivo.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::navegador::{evaluar_async, js, Navegador, OpcionesNavegador, AYUDA_JS};

pub const URL_TARIFAS: &str = "https://shalom.com.pe/tarifas/";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrecioPaquete {
    pub paquete: String,
    pub precio: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub precio_kilo: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub precio_volumen: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub medidas: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cotizacion {
    pub origen: String,
    pub destino: String,
    /// La agencia que Shalom ofreció y se eligió para el texto de origen.
    pub origen_elegido: String,
    pub destino_elegido: String,
    /// "terrestre" o "aereo".
    pub servicio: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tiempo: Option<String>,
    pub precios: Vec<PrecioPaquete>,
    pub consultado_en: String,
}

#[derive(Debug, Clone)]
pub struct OpcionesTarifa {
    pub navegador: OpcionesNavegador,
    pub url: String,
    pub timeout: Duration,
}

impl Default for OpcionesTarifa {
    fn default() -> Self {
        Self {
            navegador: OpcionesNavegador::desde_entorno(),
            url: std::env::var("SHALOM_URL_TARIFAS").unwrap_or_else(|_| URL_TARIFAS.into()),
            timeout: Duration::from_secs(40),
        }
    }
}

/// Elige origen y destino, pulsa «Ver Tarifas» y lee cada tamaño de paquete.
/// Devuelve `{fase:"listo", ...}` o `{fase:"error", mensaje}`.
const SCRIPT_COTIZAR: &str = r#"
const elegir = async (ph, valor) => {
  let campo = null;
  for (let i = 0; i < 40 && !campo; i += 1) { campo = [...document.querySelectorAll('input')].find((e) => norm(e.placeholder) === norm(ph) && !e.disabled); if (!campo) await dormir(300); }
  if (!campo) return { error: 'No encontré el campo «' + ph + '»: Shalom cambió su página.' };
  campo.focus(); poner(campo, ''); await dormir(150); poner(campo, valor);
  let opciones = [];
  for (let i = 0; i < 25; i += 1) {
    await dormir(250);
    opciones = [...document.querySelectorAll('[role=menu] [role=none] > *')].filter(visible);
    if (opciones.length) break;
  }
  if (!opciones.length) return { error: 'Shalom no ofreció ninguna agencia para «' + valor + '».' };
  const v = norm(valor);
  const op = opciones.find((o) => norm(texto(o)) === v) || opciones.find((o) => norm(texto(o)).includes(v)) || opciones[0];
  const elegida = texto(op);
  op.click();
  await dormir(500);
  return { elegida };
};
if (__AEREO__) { const a = [...document.querySelectorAll('input[type=checkbox]')].find((c) => /aereo/.test(norm(c.getAttribute('aria-label') || (c.parentElement ? c.parentElement.textContent : '')))); if (a && !a.checked) { a.click(); await dormir(300); } }
const o = await elegir('Ingresa origen', __ORIGEN__); if (o.error) return JSON.stringify({ fase: 'error', mensaje: o.error });
const d = await elegir('Ingresa destino', __DESTINO__); if (d.error) return JSON.stringify({ fase: 'error', mensaje: d.error });
const tituloTarifas = () => [...document.querySelectorAll('p')].find((p) => norm(texto(p)) === 'tipo de mercaderia');
let ver = null;
for (let i = 0; i < 20 && !ver && !tituloTarifas(); i += 1) { ver = [...document.querySelectorAll('button')].find((b) => /ver tarifas/.test(norm(texto(b)))); if (!ver) await dormir(300); }
if (ver) ver.click();
else if (!tituloTarifas()) return JSON.stringify({ fase: 'error', mensaje: 'No apareció el botón «Ver Tarifas».' });
let titulo = null;
for (let i = 0; i < 60 && !titulo; i += 1) { await dormir(300); titulo = tituloTarifas(); }
if (!titulo) return JSON.stringify({ fase: 'error', mensaje: 'Shalom no mostró las tarifas para esa ruta.' });
const sec = titulo.parentElement.parentElement; const raiz = sec.parentElement;
const num = (t) => (t ? parseFloat(t.replace(',', '.')) : null);
const leer = () => {
  const nombre = texto(sec.querySelector('div.text-xl')) || '';
  const t = texto(raiz);
  const precio = (t.match(/Precio S\/\s?([\d.,]+)/) || [])[1];
  return { paquete: nombre.replace(/^Paquete\s+/i, 'PAQUETE ').toUpperCase(), precio: num(precio),
    precio_kilo: num((t.match(/Precio por kilo: S\/\.?\s?([\d.,]+)/) || [])[1]),
    precio_volumen: num((t.match(/Precio por volumen: S\/\.?\s?([\d.,]+)/) || [])[1]),
    medidas: ((t.match(/(\d+\s?x\s?\d+\s?x\s?\d+\s?cm(?:\s+Peso m[aá]x\.?\s+[\d.,]+\s?(?:kg|gr))?)/i) || [])[1]) || null };
};
const tiempo = ((texto(raiz).match(/llegada ([^.]+)\./) || [])[1]) || null;
const anterior = () => sec.querySelector('div.w-\\[42px\\] button');
const siguiente = () => sec.querySelector('div.w-\\[52px\\] button');
for (let i = 0; i < 10 && anterior(); i += 1) { anterior().click(); await dormir(250); }
const precios = []; const vistos = new Set();
const anotar = () => { const r = leer(); if (r.paquete && r.precio != null && !vistos.has(r.paquete)) { vistos.add(r.paquete); precios.push(r); } };
for (let vuelta = 0; vuelta < 12; vuelta += 1) {
  const tamanos = [...sec.querySelectorAll('div.flex.flex-row button')];
  if (!tamanos.length) anotar();
  for (const b of tamanos) { b.click(); await dormir(450); anotar(); }
  const antes = leer().paquete; const s = siguiente(); if (!s) break; s.click(); await dormir(600);
  if (leer().paquete === antes) break;
}
if (!precios.length) return JSON.stringify({ fase: 'error', mensaje: 'No pude leer los precios: Shalom cambió su página.' });
return JSON.stringify({ fase: 'listo', origen_elegido: o.elegida, destino_elegido: d.elegida, tiempo, precios });
"#;

#[derive(Deserialize)]
struct Lectura {
    fase: String,
    #[serde(default)]
    mensaje: String,
    #[serde(default)]
    origen_elegido: String,
    #[serde(default)]
    destino_elegido: String,
    #[serde(default)]
    tiempo: Option<String>,
    #[serde(default)]
    precios: Vec<PrecioPaquete>,
}

/// Arma el script con los valores ya escapados.
pub fn script_cotizar(origen: &str, destino: &str, aereo: bool) -> String {
    format!(
        "{AYUDA_JS}\n{}",
        SCRIPT_COTIZAR
            .replace("__ORIGEN__", &js(origen))
            .replace("__DESTINO__", &js(destino))
            .replace("__AEREO__", if aereo { "true" } else { "false" })
    )
}

/// Consulta la calculadora pública de Shalom para una ruta.
pub async fn cotizar_en_shalom(
    origen: &str,
    destino: &str,
    aereo: bool,
    op: &OpcionesTarifa,
) -> Result<Cotizacion, String> {
    if origen.trim().is_empty() || destino.trim().is_empty() {
        return Err("Indica origen y destino (nombre de agencia, distrito o ciudad).".into());
    }
    let nav = Navegador::abrir(&op.navegador).await?;
    let r = async {
        let pagina = nav.pagina(&op.url).await?;
        let script = script_cotizar(origen, destino, aereo);
        let l: Lectura = tokio::time::timeout(op.timeout, evaluar_async(&pagina, &script))
            .await
            .map_err(|_| "La calculadora de Shalom tardó demasiado.".to_string())??;
        if l.fase != "listo" {
            return Err(l.mensaje);
        }
        Ok(Cotizacion {
            origen: origen.into(),
            destino: destino.into(),
            origen_elegido: l.origen_elegido,
            destino_elegido: l.destino_elegido,
            servicio: if aereo { "aereo" } else { "terrestre" }.into(),
            tiempo: l.tiempo,
            precios: l.precios,
            consultado_en: crate::ahora(),
        })
    }
    .await;
    nav.cerrar().await;
    r
}
