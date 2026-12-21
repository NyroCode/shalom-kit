//! # shalom-rastreo
//!
//! Lee la página pública de rastreo de Shalom (<https://shalom.com.pe/rastrea>)
//! con un Chrome real, como lo haría una persona: escribe el N° de orden y el
//! código del ticket, pulsa Buscar y lee el estado.
//!
//! La idea de leer el título del estado y esperar a que Shalom lo pinte (llega en
//! dos pasos) viene de `rastrear-envio` de skills-finangher
//! (<https://github.com/lucasBecrod/skills-finangher>, MIT, © 2026 Finangher; ver NOTICE).
//!
//! Límites honestos (ver docs/limites.md):
//! - No inicia sesión ni usa contraseñas.
//! - Si Shalom pide login o muestra un captcha, devuelve `Bloqueado`. NO lo resuelve.
//! - Si Shalom cambia su página, devuelve `SinRespuesta`. Ajusta [`SCRIPT_LLENAR`] y
//!   [`SCRIPT_LEER`] y prueba con una guía real tuya.
//! - Úsalo cuando alguien pregunta por su pedido; no para barrer cientos de guías.
//! - No devuelve nombre ni DNI de quien recogió salvo que lo pidas (`con_destinatario`).

use std::time::{Duration, Instant};

use chromiumoxide::browser::{Browser, BrowserConfig};
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use shalom_core::validar::validar_numero_guia;
use shalom_core::EstadoEnvio;

pub mod agencias_oficiales;
pub mod navegador;
pub mod pro;
pub mod tarifa_real;

pub const URL_RASTREO: &str = "https://shalom.com.pe/rastrea";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorRastreo {
    /// Número o código mal escritos.
    Uso,
    NoEncontrada,
    /// Shalom pidió login o captcha.
    Bloqueado,
    /// La página no respondió como se esperaba (cambió, se cayó, tardó demasiado).
    SinRespuesta,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResultadoRastreo {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estado: Option<EstadoEnvio>,
    /// Texto tal cual lo publica Shalom ("En destino", "Demora de envíos"...).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estado_shalom: Option<String>,
    /// Fecha desde la que rige el estado, como la publica Shalom ("14/11/26 16:40").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub desde: Option<String>,
    /// Aviso de Shalom fuera de las etapas normales.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aviso: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorRastreo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mensaje: Option<String>,
    pub consultado_en: String,
}

impl ResultadoRastreo {
    fn fallo(error: ErrorRastreo, mensaje: impl Into<String>) -> Self {
        Self {
            ok: false,
            estado: None,
            estado_shalom: None,
            desde: None,
            aviso: None,
            error: Some(error),
            mensaje: Some(mensaje.into()),
            consultado_en: ahora(),
        }
    }
}

pub(crate) fn ahora() -> String {
    chrono::Local::now()
        .fixed_offset()
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

/// Traduce las etapas públicas de Shalom a los estados del kit.
/// Los avisos ("Demora de envíos") no cambian el estado.
pub fn estado_desde_shalom(texto: &str) -> Option<EstadoEnvio> {
    match shalom_core::agencias::normalizar_texto_simple(texto).as_str() {
        "en origen" => Some(EstadoEnvio::EnOrigen),
        "en transito" => Some(EstadoEnvio::EnTransito),
        "en destino" => Some(EstadoEnvio::EnDestino),
        "entregado" => Some(EstadoEnvio::Entregado),
        _ => None,
    }
}

/// Llena el formulario de rastreo. Todo lo que depende del HTML de Shalom está en
/// estos dos scripts, para cambiarlo rápido si Shalom cambia su página.
/// Recibe `__ORDEN__` y `__CODIGO__` ya escapados como JSON.
pub const SCRIPT_LLENAR: &str = r#"(() => {
  const norm = (t) => (t || '').normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
  const etiqueta = (el) => norm([el.getAttribute('aria-label'), el.placeholder, el.name, el.id,
    ...(el.labels ? [...el.labels].map((l) => l.textContent) : [])].join(' '));
  const campos = [...document.querySelectorAll('input')].filter((el) => el.type !== 'hidden');
  const orden = campos.find((el) => /orden/.test(etiqueta(el)) && !/codigo/.test(etiqueta(el)));
  const codigo = campos.find((el) => /codigo/.test(etiqueta(el)));
  const boton = [...document.querySelectorAll('button, input[type=submit]')].find((b) => /buscar/i.test(b.textContent || b.value));
  if (!orden || !codigo || !boton) return 'sin_formulario';
  const poner = (el, v) => {
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
    setter.call(el, v);
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
  };
  poner(orden, __ORDEN__);
  poner(codigo, __CODIGO__);
  boton.click();
  return 'ok';
})()"#;

/// Lee el resultado. Devuelve JSON: `{fase, titulo, detalle, desde}` donde fase es
/// `esperando`, `encontrada`, `no_encontrada` o `bloqueado`.
pub const SCRIPT_LEER: &str = r#"(() => {
  const cuerpo = document.body ? document.body.innerText : '';
  // Ojo: no buscar "captcha" a secas; la página siempre muestra el sello "protected by reCAPTCHA".
  if (/inicia(r)? sesi[oó]n para|token de seguridad requerido|verifica que eres humano/i.test(cuerpo)) return JSON.stringify({ fase: 'bloqueado' });
  if (/No se encontr[oó] la orden/i.test(cuerpo)) return JSON.stringify({ fase: 'no_encontrada' });
  const marca = [...document.querySelectorAll('body *')].find((el) => el.children.length === 0 && /N° DE ORDEN:/i.test(el.textContent));
  if (!marca) return JSON.stringify({ fase: 'esperando' });
  let tarjeta = marca;
  for (let i = 0; i < 4 && tarjeta.parentElement; i += 1) tarjeta = tarjeta.parentElement;
  const texto = (el) => (el ? el.innerText.replace(/\s+/g, ' ').trim() : '');
  const titulo = texto(tarjeta.querySelector('.text-4xl'));
  // Shalom pinta primero la tarjeta vacía y el estado llega en otra respuesta.
  if (!titulo) return JSON.stringify({ fase: 'esperando' });
  return JSON.stringify({ fase: 'encontrada', titulo, detalle: texto(tarjeta.querySelector('p.text-silver-title')), desde: texto(marca.nextElementSibling) });
})()"#;

#[derive(Deserialize)]
struct Lectura {
    fase: String,
    #[serde(default)]
    titulo: String,
    #[serde(default)]
    detalle: String,
    #[serde(default)]
    desde: String,
}

#[derive(Debug, Clone)]
pub struct Opciones {
    /// Ruta al ejecutable de Chrome o Chromium. `None`: lo busca solo (o usa la variable CHROME).
    pub chrome: Option<String>,
    pub con_ventana: bool,
    pub timeout: Duration,
    /// Incluir el detalle de Shalom aunque nombre a quien recogió. Solo si la tienda lo pide.
    pub con_destinatario: bool,
    /// Para pruebas: otra página con la misma forma que la de Shalom.
    pub url: String,
}

impl Default for Opciones {
    fn default() -> Self {
        Self {
            chrome: std::env::var("CHROME").ok(),
            con_ventana: false,
            timeout: Duration::from_secs(30),
            con_destinatario: false,
            url: std::env::var("SHALOM_URL_RASTREO").unwrap_or_else(|_| URL_RASTREO.into()),
        }
    }
}

/// Convierte lo leído en la página en un resultado. Es pura: se prueba sin navegador.
fn interpretar(l: &Lectura, con_destinatario: bool) -> ResultadoRastreo {
    let estado = estado_desde_shalom(&l.titulo);
    let fecha = extraer_fecha(&l.desde);
    let nombra_persona = l.detalle.contains("DNI")
        || l.detalle
            .split(|c: char| !c.is_ascii_digit())
            .any(|n| (8..=12).contains(&n.len()));
    ResultadoRastreo {
        ok: true,
        estado,
        estado_shalom: Some(l.titulo.clone()),
        desde: estado.and(fecha),
        aviso: if estado.is_some() || l.detalle.is_empty() || (nombra_persona && !con_destinatario)
        {
            None
        } else {
            Some(l.detalle.clone())
        },
        error: None,
        mensaje: None,
        consultado_en: ahora(),
    }
}

/// "Desde el 14/11/26 a las 16:40" → "14/11/26 16:40".
fn extraer_fecha(t: &str) -> Option<String> {
    let i = t.find(|c: char| c.is_ascii_digit())?;
    let resto = &t[i..];
    let fecha: String = resto.chars().take(8).collect();
    let ok = fecha.len() == 8
        && fecha.chars().enumerate().all(|(k, c)| {
            if k == 2 || k == 5 {
                c == '/'
            } else {
                c.is_ascii_digit()
            }
        });
    if !ok {
        return None;
    }
    let hora = resto
        .find(" a las ")
        .map(|j| resto[j + 7..].chars().take(5).collect::<String>());
    Some(match hora {
        Some(h) if h.len() == 5 && h.as_bytes()[2] == b':' => format!("{fecha} {h}"),
        _ => fecha,
    })
}

/// Consulta el estado de una guía en la página pública de Shalom.
pub async fn rastrear(numero: &str, codigo: &str, op: &Opciones) -> ResultadoRastreo {
    if !validar_numero_guia(numero, codigo).is_empty() {
        return ResultadoRastreo::fallo(
            ErrorRastreo::Uso,
            "Número (8 a 12 dígitos) o código (4 caracteres) mal formados.",
        );
    }
    match rastrear_con_navegador(numero, &codigo.to_uppercase(), op).await {
        Ok(r) => r,
        Err(e) => ResultadoRastreo::fallo(ErrorRastreo::SinRespuesta, e),
    }
}

async fn rastrear_con_navegador(
    numero: &str,
    codigo: &str,
    op: &Opciones,
) -> Result<ResultadoRastreo, String> {
    let mut cfg = BrowserConfig::builder().no_sandbox().arg("--disable-gpu");
    if op.con_ventana {
        cfg = cfg.with_head();
    }
    if let Some(ruta) = &op.chrome {
        cfg = cfg.chrome_executable(ruta);
    }
    let cfg = cfg.build().map_err(|e| {
        format!("No encontré Chrome: {e}. Instálalo o indica la ruta con CHROME=/ruta/a/chrome.")
    })?;
    let (mut navegador, mut manejador) = Browser::launch(cfg)
        .await
        .map_err(|e| format!("No pude abrir Chrome: {e}"))?;
    let tarea = tokio::spawn(async move { while manejador.next().await.is_some() {} });

    let resultado = async {
        let pagina = navegador.new_page(op.url.as_str()).await.map_err(|e| format!("No abrió la página de rastreo: {e}"))?;
        let _ = pagina.wait_for_navigation().await;
        let script = SCRIPT_LLENAR
            .replace("__ORDEN__", &serde_json::to_string(numero).unwrap_or_default())
            .replace("__CODIGO__", &serde_json::to_string(codigo).unwrap_or_default());
        // El formulario puede tardar en aparecer (la página se arma con JavaScript).
        let inicio = Instant::now();
        loop {
            let r: String = pagina.evaluate(script.as_str()).await.map_err(|e| e.to_string())?.into_value().map_err(|e| e.to_string())?;
            if r == "ok" {
                break;
            }
            if inicio.elapsed() > op.timeout {
                return Ok(ResultadoRastreo::fallo(ErrorRastreo::SinRespuesta, "No encontré el formulario de rastreo: Shalom cambió su página."));
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
        let inicio = Instant::now();
        loop {
            let crudo: String = pagina.evaluate(SCRIPT_LEER).await.map_err(|e| e.to_string())?.into_value().map_err(|e| e.to_string())?;
            let l: Lectura = serde_json::from_str(&crudo).map_err(|e| e.to_string())?;
            match l.fase.as_str() {
                "encontrada" => return Ok(interpretar(&l, op.con_destinatario)),
                "no_encontrada" => return Ok(ResultadoRastreo::fallo(ErrorRastreo::NoEncontrada, "Shalom no encontró la orden: revisa número y código del ticket.")),
                "bloqueado" => {
                    return Ok(ResultadoRastreo::fallo(ErrorRastreo::Bloqueado, "Shalom pidió login o captcha. No se resuelve: consulta a mano en la web de Shalom."))
                }
                _ if inicio.elapsed() > op.timeout => {
                    return Ok(ResultadoRastreo::fallo(ErrorRastreo::SinRespuesta, "Shalom no mostró el estado a tiempo: no se pudo consultar."))
                }
                _ => tokio::time::sleep(Duration::from_millis(300)).await,
            }
        }
    }
    .await;

    let _ = navegador.close().await;
    let _ = navegador.wait().await;
    tarea.abort();
    resultado
}

/// Máximo de guías por lote, igual que los archivos de carga masiva.
pub const MAX_LOTE: usize = 50;

/// Lee guías de un CSV con columnas `numero` (u `orden`) y `codigo`. Máximo 50.
pub fn guias_desde_csv(texto: &str) -> Result<Vec<(String, String)>, String> {
    let filas = shalom_core::csv::leer_csv(texto)?;
    let clave = |k: &str| shalom_core::agencias::normalizar_texto_simple(k).replace(' ', "_");
    let mut out = Vec::new();
    for (i, f) in filas.iter().enumerate() {
        let campo = |nombres: &[&str]| {
            f.iter()
                .find(|(k, v)| nombres.contains(&clave(k).as_str()) && !v.trim().is_empty())
                .map(|(_, v)| v.trim().to_string())
        };
        let numero = campo(&[
            "numero",
            "numero_orden",
            "numero_de_orden",
            "orden",
            "nro_orden",
            "guia",
        ]);
        let codigo = campo(&[
            "codigo",
            "codigo_ticket",
            "codigo_del_ticket",
            "codigo_guia",
        ]);
        match (numero, codigo) {
            (Some(n), Some(c)) => out.push((n, c)),
            _ => {
                return Err(format!(
                    "Fila {}: falta el número de orden o el código.",
                    i + 2
                ))
            }
        }
    }
    if out.len() > MAX_LOTE {
        return Err(format!(
            "Son {} guías: el máximo por lote es {MAX_LOTE}. Pártelo en varios archivos.",
            out.len()
        ));
    }
    Ok(out)
}

/// Rastrea varias guías una tras otra. Si Shalom bloquea (captcha o login), para ahí:
/// seguir insistiendo solo empeora el bloqueo. Las que no se intentaron quedan como `Bloqueado`.
pub async fn rastrear_lote(
    guias: &[(String, String)],
    op: &Opciones,
) -> Vec<(String, String, ResultadoRastreo)> {
    let mut out = Vec::new();
    let mut bloqueado = false;
    for (numero, codigo) in guias.iter().take(MAX_LOTE) {
        let r = if bloqueado {
            ResultadoRastreo {
                ok: false,
                estado: None,
                estado_shalom: None,
                desde: None,
                aviso: None,
                error: Some(ErrorRastreo::Bloqueado),
                mensaje: Some("No se intentó: Shalom bloqueó una guía anterior.".into()),
                consultado_en: ahora(),
            }
        } else {
            rastrear(numero, codigo, op).await
        };
        bloqueado |= r.error == Some(ErrorRastreo::Bloqueado);
        out.push((numero.clone(), codigo.clone(), r));
    }
    out
}

/// Qué pedidos cambian de estado según el rastreo: `(codigo_pedido, estado_nuevo)`.
/// Solo cambios que el ciclo de vida permite (no retrocede ni salta imposibles).
pub fn cambios_por_rastreo(
    pedidos: &[shalom_core::Pedido],
    resultados: &[(String, String, ResultadoRastreo)],
) -> Vec<(String, EstadoEnvio)> {
    let mut out = Vec::new();
    for (numero, _, r) in resultados {
        let Some(nuevo) = r.estado else { continue };
        if let Some(p) = pedidos
            .iter()
            .find(|p| p.guia.as_ref().is_some_and(|g| &g.numero == numero))
        {
            if p.estado != nuevo && shalom_core::plazos::puede_pasar(p.estado, nuevo) {
                out.push((p.codigo.clone(), nuevo));
            }
        }
    }
    out
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lee_guias_de_un_csv_y_respeta_el_maximo() {
        let g =
            guias_desde_csv("Número de orden;Código\n104167642;9DPK\n104167643;AB12\n").unwrap();
        assert_eq!(
            g,
            vec![
                ("104167642".into(), "9DPK".into()),
                ("104167643".into(), "AB12".into())
            ]
        );
        assert!(guias_desde_csv("numero,codigo\n1,\n")
            .unwrap_err()
            .contains("Fila 2"));
        let muchas: String = std::iter::once("numero,codigo".to_string())
            .chain((0..51).map(|i| format!("{},{}", 100000000 + i, "AB12")))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(guias_desde_csv(&muchas).unwrap_err().contains("máximo"));
    }

    #[test]
    fn solo_aplica_cambios_posibles() {
        let base = |codigo: &str, numero: &str, estado: EstadoEnvio| {
            let mut p: shalom_core::Pedido = serde_json::from_value(serde_json::json!({
                "codigo": codigo, "destinatario": {"documento": "45678912", "celular": "987654321"},
                "total": 0.0, "estado": "guia_creada", "creado_en": ""
            }))
            .unwrap();
            p.guia = Some(shalom_core::Guia {
                numero: numero.into(),
                codigo: "AB12".into(),
            });
            p.estado = estado;
            p
        };
        let pedidos = vec![
            base("P1", "1", EstadoEnvio::EnTransito),
            base("P2", "2", EstadoEnvio::Entregado),
            base("P3", "3", EstadoEnvio::EnDestino),
        ];
        let r = |e: Option<EstadoEnvio>| ResultadoRastreo {
            ok: e.is_some(),
            estado: e,
            estado_shalom: None,
            desde: None,
            aviso: None,
            error: None,
            mensaje: None,
            consultado_en: String::new(),
        };
        let res = vec![
            ("1".into(), "AB12".into(), r(Some(EstadoEnvio::EnDestino))),
            ("2".into(), "AB12".into(), r(Some(EstadoEnvio::EnTransito))), // no retrocede
            ("3".into(), "AB12".into(), r(Some(EstadoEnvio::EnDestino))),  // sin cambio
        ];
        assert_eq!(
            cambios_por_rastreo(&pedidos, &res),
            vec![("P1".to_string(), EstadoEnvio::EnDestino)]
        );
    }

    fn l(titulo: &str, detalle: &str, desde: &str) -> Lectura {
        Lectura {
            fase: "encontrada".into(),
            titulo: titulo.into(),
            detalle: detalle.into(),
            desde: desde.into(),
        }
    }

    #[test]
    fn traduce_etapas() {
        assert_eq!(
            estado_desde_shalom("EN TRÁNSITO"),
            Some(EstadoEnvio::EnTransito)
        );
        assert_eq!(estado_desde_shalom("Demora de envíos"), None);
    }

    #[test]
    fn interpreta_estado_con_fecha() {
        let r = interpretar(&l("En destino", "", "Desde el 14/11/26 a las 16:40"), false);
        assert_eq!(
            (r.estado, r.desde.as_deref()),
            (Some(EstadoEnvio::EnDestino), Some("14/11/26 16:40"))
        );
    }

    #[test]
    fn aviso_sin_datos_personales() {
        let r = interpretar(
            &l(
                "Demora de envíos",
                "Recogido por JUAN PEREZ DNI 45678912",
                "x",
            ),
            false,
        );
        assert_eq!((r.estado, r.aviso), (None, None));
        let r = interpretar(
            &l("Demora de envíos", "Lluvias en la carretera", "x"),
            false,
        );
        assert_eq!(r.aviso.as_deref(), Some("Lluvias en la carretera"));
    }

    #[tokio::test]
    async fn valida_antes_de_abrir_chrome() {
        let r = rastrear("12", "X", &Opciones::default()).await;
        assert_eq!(r.error, Some(ErrorRastreo::Uso));
    }
}
