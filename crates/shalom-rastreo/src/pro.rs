//! Shalom Pro (<https://pro.shalom.pe>) con la sesión que abre **una persona de la tienda**.
//!
//! - shalom-kit abre una ventana de Chrome en la pantalla de ingreso y espera. La persona
//!   escribe su correo y su contraseña ahí. shalom-kit no toca esos campos, no los lee y no
//!   guarda la contraseña: solo reutiliza la sesión abierta en esa ventana.
//! - La sesión la guarda Chrome en su carpeta de perfil (`~/.shalom-kit/perfil-pro`), como
//!   cuando marcas «Recuérdame» en tu navegador. Borrar esa carpeta cierra la sesión.
//! - Shalom Pro admite una sola sesión: si alguien entra desde otra computadora, esta se
//!   cierra y los trabajos responden `SinSesion` hasta que la persona vuelva a entrar.
//! - No resuelve captchas ni usa la API interna (va cifrada): opera las pantallas.
//! - Registrar envíos cuesta dinero: [`SesionPro::subir_lote`] solo pulsa «Registrar envíos»
//!   si se lo piden; si no, deja los envíos en la revisión de Shalom Pro con su precio.
//!
//! Todo lo que depende del HTML de Shalom Pro vive en los scripts de este archivo. Si Shalom
//! cambia sus pantallas, `shalom-kit pro explorar` muestra los botones y menús que ve y
//! `--diagnostico <carpeta>` guarda la página para ajustar el script.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chromiumoxide::cdp::browser_protocol::page::CaptureScreenshotFormat;
use chromiumoxide::page::ScreenshotParams;
use chromiumoxide::Page;
use serde::{Deserialize, Serialize};

use crate::navegador::{
    direccion, esperar_fase, evaluar, evaluar_async, ir, js, poner_archivo, Navegador,
    OpcionesNavegador, AYUDA_JS,
};

pub const URL_PRO: &str = "https://pro.shalom.pe";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodigoErrorPro {
    /// No hay sesión abierta: una persona tiene que entrar en la ventana.
    SinSesion,
    /// Shalom rechazó el navegador o pidió verificar que es humano.
    Bloqueado,
    /// No está lo que se buscó (la orden no figura, por ejemplo).
    NoEncontrado,
    /// La pantalla no tiene la forma esperada: Shalom la cambió.
    CambioPagina,
    /// Datos mal escritos.
    Uso,
    /// Shalom respondió con un error propio (lo dice el mensaje).
    Shalom,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorPro {
    pub codigo: CodigoErrorPro,
    pub mensaje: String,
}

impl ErrorPro {
    fn new(codigo: CodigoErrorPro, mensaje: impl Into<String>) -> Self {
        Self {
            codigo,
            mensaje: mensaje.into(),
        }
    }
}

impl std::fmt::Display for ErrorPro {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.mensaje)
    }
}

impl From<String> for ErrorPro {
    fn from(m: String) -> Self {
        ErrorPro::new(CodigoErrorPro::CambioPagina, m)
    }
}

type R<T> = Result<T, ErrorPro>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilaPendiente {
    pub orden: String,
    pub codigo: String,
    pub texto: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilaTabla {
    pub texto: String,
    pub columnas: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Documento {
    pub texto: String,
    pub enlace: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnvioEnRevision {
    pub texto: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub documento: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub precio: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrdenRegistrada {
    pub orden: String,
    pub codigo: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub documento: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResultadoLote {
    pub envios: Vec<EnvioEnRevision>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<f64>,
    pub registrado: bool,
    pub ordenes: Vec<OrdenRegistrada>,
    /// Lo que Shalom dijo al validar el archivo.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aviso: Option<String>,
}

#[derive(Debug, Clone)]
pub struct OpcionesPro {
    pub navegador: OpcionesNavegador,
    /// `https://pro.shalom.pe`, o una página local en las pruebas.
    pub base: String,
    /// Cuánto esperar a que una pantalla cargue.
    pub timeout: Duration,
}

impl Default for OpcionesPro {
    fn default() -> Self {
        Self {
            navegador: OpcionesNavegador {
                con_ventana: true,
                perfil: Some(perfil_por_defecto()),
                ..OpcionesNavegador::desde_entorno()
            },
            base: std::env::var("SHALOM_URL_PRO").unwrap_or_else(|_| URL_PRO.into()),
            timeout: Duration::from_secs(45),
        }
    }
}

/// `~/.shalom-kit/perfil-pro` (o la carpeta actual si no hay HOME).
pub fn perfil_por_defecto() -> PathBuf {
    let casa = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    casa.join(".shalom-kit").join("perfil-pro")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstadoPro {
    Dentro,
    Fuera,
    Bloqueado,
}

/// En qué situación está la pestaña. No lee ni toca los campos de correo y contraseña.
const SCRIPT_ESTADO: &str = r#"(() => {
  const cuerpo = document.body ? document.body.innerText : '';
  if (/^\s*Forbidden/i.test(cuerpo) || /verifica que eres humano|acceso denegado/i.test(cuerpo)) return JSON.stringify({ fase: 'bloqueado' });
  if (/\/login\b/.test(location.pathname) || document.querySelector('#formLogin, input[type=password]')) return JSON.stringify({ fase: 'fuera' });
  if (!document.body || document.readyState === 'loading') return JSON.stringify({ fase: 'esperando' });
  return JSON.stringify({ fase: 'dentro' });
})()"#;

/// Cierra los avisos que tapan el menú (Shalom Puntos y similares).
const SCRIPT_CERRAR_AVISOS: &str = r#"(() => {
  const b = document.querySelectorAll('.loyalty-popup .popup-close, .loyalty-popup-overlay button.popup-close, button.popup-close[aria-label="Cerrar"]');
  b.forEach((x) => x.click());
  return JSON.stringify({ cerrados: b.length });
})()"#;

/// Lee las filas de «Envíos pendientes».
const SCRIPT_PENDIENTES: &str = r#"(() => {
  const filas = [...document.querySelectorAll('.shipment-row')];
  const vacio = /no (tienes|hay|existen) env[ií]os/i.test(document.body ? document.body.innerText : '');
  if (!filas.length && !vacio) return JSON.stringify({ fase: 'esperando' });
  const t = (el) => (el ? el.innerText.replace(/\s+/g, ' ').trim() : '');
  return JSON.stringify({ fase: 'listo', filas: filas.map((f) => ({ orden: t(f.querySelector('.order-number')).replace(/\D/g, ''), codigo: t(f.querySelector('.code-value')), texto: t(f).slice(0, 300) })) });
})()"#;

/// Busca la fila de una orden y consigue el PDF de su rótulo: atrapa la pestaña que abriría
/// el botón y descarga el PDF con la misma sesión.
const SCRIPT_ROTULO: &str = r#"
const fila = [...document.querySelectorAll('.shipment-row')].find((f) => texto(f.querySelector('.order-number')).replace(/\D/g, '') === __ORDEN__);
if (!fila) return JSON.stringify({ fase: 'no_encontrado' });
const boton = fila.querySelector('.btn-download-label') || [...fila.querySelectorAll('a,button')].find((b) => /r[oó]tulo/i.test(texto(b) + ' ' + (b.title || '')));
if (!boton) return JSON.stringify({ fase: 'cambio', mensaje: 'La fila no tiene el botón del rótulo.' });
let url = boton.tagName === 'A' && boton.href && !/^javascript/i.test(boton.href) ? boton.href : null;
if (!url) {
  const abrir = window.open; let atrapada = null;
  window.open = (u) => { atrapada = u; return null; };
  boton.click();
  for (let i = 0; i < 40 && !atrapada; i += 1) await dormir(250);
  window.open = abrir;
  url = atrapada ? new URL(atrapada, location.href).href : null;
}
if (!url) return JSON.stringify({ fase: 'cambio', mensaje: 'El botón del rótulo no abrió ningún documento.' });
const r = await fetch(url, { credentials: 'include' });
const buf = await r.arrayBuffer();
const pdf = new TextDecoder('latin1').decode(new Uint8Array(buf.slice(0, 4))) === '%PDF';
if (!pdf) return JSON.stringify({ fase: 'cambio', mensaje: 'Shalom no devolvió un PDF (respondió ' + r.status + ').' });
return JSON.stringify({ fase: 'listo', pdf: aBase64(buf) });
"#;

/// Entra a una sección del menú por su nombre (el menú de Shalom Pro no usa enlaces).
const SCRIPT_MENU: &str = r#"
const patron = new RegExp(__PATRON__, 'i');
const candidatos = [...document.querySelectorAll('.figma-dropdown-item, nav a, aside a, .sidebar a, a, button, li')].filter((e) => patron.test(texto(e)) && texto(e).length < 60);
const destino = candidatos.find(visible) || candidatos[0];
if (!destino) return JSON.stringify({ fase: 'no_encontrado', opciones: [...document.querySelectorAll('.figma-dropdown-item, nav a, aside a')].map(texto).filter(Boolean).slice(0, 40) });
// Si es un submenú oculto, primero se abre su padre.
let padre = destino.parentElement;
for (let i = 0; i < 4 && padre && !visible(destino); i += 1) { if (padre.click) padre.click(); await dormir(250); padre = padre.parentElement; }
// Se pulsa después de responder: si el menú cambia de página, la respuesta ya salió.
setTimeout(() => destino.click(), 50);
return JSON.stringify({ fase: 'listo', ruta: location.pathname });
"#;

/// Lee tablas o tarjetas de la pantalla actual.
const SCRIPT_TABLA: &str = r#"(() => {
  const t = (el) => (el ? el.innerText.replace(/\s+/g, ' ').trim() : '');
  const filasTabla = [...document.querySelectorAll('table tbody tr')].filter((f) => f.children.length > 1);
  if (filasTabla.length) return JSON.stringify({ fase: 'listo', filas: filasTabla.map((f) => ({ texto: t(f).slice(0, 400), columnas: [...f.children].map(t) })) });
  const tarjetas = [...document.querySelectorAll('.shipment-row, .shipment-card, .history-row, .card-history, .list-group-item')];
  if (tarjetas.length) return JSON.stringify({ fase: 'listo', filas: tarjetas.map((f) => ({ texto: t(f).slice(0, 400), columnas: [] })) });
  if (/no (tienes|hay|existen|se encontraron)/i.test(document.body ? document.body.innerText : '')) return JSON.stringify({ fase: 'listo', filas: [] });
  return JSON.stringify({ fase: 'esperando' });
})()"#;

/// Enlaces a documentos (PDF, comprobantes) en la pantalla actual.
const SCRIPT_DOCUMENTOS: &str = r#"(() => {
  const t = (el) => (el ? el.innerText.replace(/\s+/g, ' ').trim() : '');
  const enlaces = [...document.querySelectorAll('a[href]')].filter((a) => /\.pdf|comprobante|boleta|factura|ticket|descargar/i.test(a.href + ' ' + t(a) + ' ' + (a.title || '')));
  if (!enlaces.length && !/no (tienes|hay|existen|se encontraron)/i.test(document.body ? document.body.innerText : '')) return JSON.stringify({ fase: 'esperando' });
  return JSON.stringify({ fase: 'listo', documentos: enlaces.map((a) => { const fila = a.closest('tr, .card, .shipment-row, li') || a; return { texto: t(fila).slice(0, 300), enlace: a.href }; }) });
})()"#;

/// Descarga la plantilla oficial de carga masiva. Atrapa enlaces, pestañas nuevas y archivos
/// que la página arma en el momento.
const SCRIPT_PLANTILLA: &str = r#"
const boton = [...document.querySelectorAll('a,button')].find((b) => /plantilla|formato|descargar/i.test(texto(b) + ' ' + (b.title || '') + ' ' + (b.getAttribute('href') || '')) && !/rótulo|rotulo/i.test(texto(b)));
if (!boton) return JSON.stringify({ fase: 'cambio', mensaje: 'No encontré el botón para descargar la plantilla.' });
let url = boton.tagName === 'A' && boton.href && !/^(javascript|blob)/i.test(boton.href) && !/#$/.test(boton.href) ? boton.href : null;
let blob = null;
if (!url) {
  const abrir = window.open, crear = URL.createObjectURL, clic = HTMLAnchorElement.prototype.click;
  window.open = (u) => { url = new URL(u, location.href).href; return null; };
  URL.createObjectURL = (b) => { blob = b; return crear.call(URL, b); };
  HTMLAnchorElement.prototype.click = function () { if (this.href && !/^blob:/.test(this.href)) url = this.href; if (!/^blob:/.test(this.href)) return clic.call(this); };
  boton.click();
  for (let i = 0; i < 60 && !url && !blob; i += 1) await dormir(250);
  window.open = abrir; URL.createObjectURL = crear; HTMLAnchorElement.prototype.click = clic;
}
let buf = null;
if (blob) buf = await blob.arrayBuffer();
else if (url) { const r = await fetch(url, { credentials: 'include' }); buf = await r.arrayBuffer(); }
if (!buf) return JSON.stringify({ fase: 'cambio', mensaje: 'El botón no descargó ningún archivo.' });
const firma = new Uint8Array(buf.slice(0, 2));
if (!(firma[0] === 0x50 && firma[1] === 0x4b)) return JSON.stringify({ fase: 'cambio', mensaje: 'Lo descargado no es un Excel.' });
return JSON.stringify({ fase: 'listo', xlsx: aBase64(buf) });
"#;

/// Lee el aviso de SweetAlert2 que muestra Shalom Pro, si hay uno.
const SCRIPT_AVISO: &str = r#"(() => {
  const c = document.querySelector('.swal2-container.swal2-shown, .swal2-container.swal2-backdrop-show');
  if (!c) return JSON.stringify({ fase: 'esperando' });
  const t = (el) => (el ? el.innerText.replace(/\s+/g, ' ').trim() : '');
  const tipo = ['error', 'warning', 'success', 'info', 'question'].find((k) => { const i = c.querySelector('.swal2-icon.swal2-' + k); return i && (i.offsetWidth || i.style.display !== 'none'); }) || '';
  return JSON.stringify({ fase: 'aviso', tipo, titulo: t(c.querySelector('.swal2-title')), contenido: t(c.querySelector('#swal2-content, .swal2-html-container')) });
})()"#;

const SCRIPT_ACEPTAR_AVISO: &str = r#"(() => {
  const b = document.querySelector('.swal2-container.swal2-shown .swal2-confirm, .swal2-container.swal2-backdrop-show .swal2-confirm');
  if (b) b.click();
  return JSON.stringify({ ok: !!b });
})()"#;

/// Lee las tarjetas de la revisión del lote.
const SCRIPT_REVISION: &str = r#"(() => {
  const t = (el) => (el ? el.innerText.replace(/\s+/g, ' ').trim() : '');
  const cartas = [...document.querySelectorAll('.shipment-card')];
  if (!cartas.length) return JSON.stringify({ fase: 'esperando' });
  const num = (s) => (s ? parseFloat(s.replace(',', '.')) : null);
  const envios = cartas.map((c) => { const x = t(c); const doc = (x.match(/\b(\d{8}|\d{11}|\d{9})\b/) || [])[1] || null; const precio = num((x.match(/S\/\s?([\d.,]+)/) || [])[1]); return { texto: x.slice(0, 300), documento: doc, precio }; });
  const total = num((t(document.body).match(/total[^S]{0,20}S\/\s?([\d.,]+)/i) || [])[1]);
  return JSON.stringify({ fase: 'listo', envios, total });
})()"#;

const SCRIPT_REGISTRAR: &str = r#"(() => {
  const b = [...document.querySelectorAll('button')].find((x) => /registrar env[ií]os/i.test(x.innerText));
  if (!b) return JSON.stringify({ ok: false });
  b.click();
  return JSON.stringify({ ok: true });
})()"#;

/// Cambia la clave de recojo de una orden: abre la opción en su fila (o en su detalle) y
/// marca los 4 dígitos en el teclado de Shalom o en los campos que muestre.
const SCRIPT_CLAVE: &str = r#"
const clave = __CLAVE__;
const enDetalle = __EN_DETALLE__;
const buscarOpcion = (raiz) => [...raiz.querySelectorAll('a,button')].find((b) => /clave/i.test(texto(b) + ' ' + (b.title || '') + ' ' + (b.getAttribute('aria-label') || '')));
const fila = enDetalle ? document.createElement('div') : [...document.querySelectorAll('.shipment-row')].find((f) => texto(f.querySelector('.order-number')).replace(/\D/g, '') === __ORDEN__);
if (!fila) return JSON.stringify({ fase: 'no_encontrado' });
let opcion = enDetalle ? buscarOpcion(document) : buscarOpcion(fila);
if (!opcion && !enDetalle) {
  // La opción puede estar en el detalle de la orden: se abre y se vuelve a intentar allá.
  const detalle = fila.querySelector('.link-detail');
  if (detalle) { setTimeout(() => detalle.click(), 50); return JSON.stringify({ fase: 'ir_detalle' }); }
}
if (!opcion) return JSON.stringify({ fase: 'cambio', mensaje: 'No encontré la opción para cambiar la clave de esa orden.' });
opcion.click();
await dormir(1200);
const teclas = [...document.querySelectorAll('.input-key button, button.btn-outline-default')].filter(visible);
if (teclas.length >= 10) {
  for (const d of clave) { const t = teclas.find((b) => texto(b) === d); if (!t) return JSON.stringify({ fase: 'cambio', mensaje: 'El teclado de la clave no tiene el número ' + d + '.' }); t.click(); await dormir(200); }
} else {
  const campos = [...document.querySelectorAll('input')].filter((i) => visible(i) && !['hidden', 'checkbox', 'radio', 'password', 'email'].includes(i.type) && (/clave|codigo|código|pin/i.test((i.placeholder || '') + (i.name || '') + (i.id || '')) || i.maxLength === 1 || i.maxLength === 4));
  if (campos.length >= 4) campos.slice(0, 4).forEach((c, k) => poner(c, clave[k]));
  else if (campos.length >= 1) poner(campos[0], clave);
  else return JSON.stringify({ fase: 'cambio', mensaje: 'No encontré dónde escribir la clave nueva.' });
}
await dormir(400);
// El botón para confirmar se busca cerca del teclado o de los campos, nunca en la fila.
const ancla = teclas[0] || document.activeElement || document.body;
const enModal = (b) => !fila.contains(b) && b !== opcion;
let caja = ancla.parentElement; let confirmar = null;
const buscar = (raiz) => { const bs = [...raiz.querySelectorAll('button')].filter((b) => visible(b) && enModal(b) && !/cancelar/i.test(texto(b))); return bs.find((b) => /guardar|confirmar|actualizar|aceptar/i.test(texto(b))) || bs.find((b) => /cambiar/i.test(texto(b))); };
for (let i = 0; i < 6 && caja && !confirmar; i += 1) { confirmar = buscar(caja); caja = caja.parentElement; }
if (!confirmar) confirmar = buscar(document);
if (!confirmar) return JSON.stringify({ fase: 'cambio', mensaje: 'No encontré el botón para guardar la clave nueva.' });
confirmar.click(); await dormir(800);
return JSON.stringify({ fase: 'listo' });
"#;

/// Lista lo que hay en la pantalla para ajustar los scripts si Shalom cambia.
const SCRIPT_EXPLORAR: &str = r#"(() => {
  const t = (el) => (el ? el.innerText.replace(/\s+/g, ' ').trim() : '');
  const menu = [...document.querySelectorAll('.figma-dropdown-item, nav a, aside a, .sidebar a')].map(t).filter(Boolean);
  const botones = [...document.querySelectorAll('button, a.btn')].map(t).filter(Boolean).slice(0, 60);
  const campos = [...document.querySelectorAll('input, select, textarea')].filter((i) => i.type !== 'password' && i.type !== 'hidden').map((i) => i.tagName.toLowerCase() + ' ' + (i.type || '') + ' ' + (i.placeholder || i.name || i.id || '')).slice(0, 60);
  return JSON.stringify({ ruta: location.pathname, titulo: document.title, menu: [...new Set(menu)], botones: [...new Set(botones)], campos });
})()"#;

#[derive(Deserialize)]
struct Fase {
    fase: String,
    #[serde(default)]
    mensaje: String,
}

fn decodificar_base64(t: &str) -> R<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(t)
        .map_err(|e| ErrorPro::new(CodigoErrorPro::CambioPagina, format!("Archivo dañado: {e}")))
}

/// Saca de un texto los pares "orden + código" (N° de registro V391 - 104167642 ... 9DPK).
pub fn ordenes_en_texto(texto: &str) -> Vec<String> {
    let mut out = Vec::new();
    let b = texto.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let ini = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            let n = &texto[ini..i];
            if (8..=12).contains(&n.len()) && !out.contains(&n.to_string()) {
                out.push(n.to_string());
            }
        } else {
            i += 1;
        }
    }
    out
}

/// Revisa una clave de recojo antes de tocar Shalom Pro.
pub fn clave_valida(clave: &str) -> Result<(), String> {
    match shalom_core::validar::problema_clave(Some(clave)) {
        Some(p) => Err(p.to_string()),
        None => Ok(()),
    }
}

pub struct SesionPro {
    nav: Navegador,
    pagina: Page,
    op: OpcionesPro,
}

impl SesionPro {
    /// Abre Chrome (con ventana) en Shalom Pro. No inicia sesión: eso lo hace una persona.
    pub async fn abrir(op: &OpcionesPro) -> R<Self> {
        let nav = Navegador::abrir(&op.navegador).await?;
        let pagina = nav.pagina(&format!("{}/home", op.base)).await?;
        Ok(Self {
            nav,
            pagina,
            op: op.clone(),
        })
    }

    pub fn pagina(&self) -> &Page {
        &self.pagina
    }

    fn url(&self, ruta: &str) -> String {
        format!("{}{}", self.op.base.trim_end_matches('/'), ruta)
    }

    pub async fn estado(&self) -> R<EstadoPro> {
        let v = esperar_fase(&self.pagina, SCRIPT_ESTADO, Duration::from_secs(10)).await?;
        Ok(match v.get("fase").and_then(|f| f.as_str()) {
            Some("dentro") => EstadoPro::Dentro,
            Some("bloqueado") => EstadoPro::Bloqueado,
            _ => EstadoPro::Fuera,
        })
    }

    /// Lleva la ventana a la pantalla de ingreso (si hace falta) y espera a que una persona
    /// entre. Devuelve cuando la sesión está abierta o se acaba el tiempo.
    pub async fn esperar_ingreso(&self, limite: Duration) -> R<()> {
        if self.estado().await? == EstadoPro::Dentro {
            return Ok(());
        }
        if !direccion(&self.pagina).await.contains("/login") {
            ir(&self.pagina, &self.url("/login")).await?;
        }
        let inicio = Instant::now();
        loop {
            match self.estado().await? {
                EstadoPro::Dentro => {
                    let _: serde_json::Value = evaluar(&self.pagina, SCRIPT_CERRAR_AVISOS).await?;
                    return Ok(());
                }
                EstadoPro::Bloqueado => {
                    return Err(ErrorPro::new(
                        CodigoErrorPro::Bloqueado,
                        "Shalom Pro rechazó el navegador o pidió verificar que eres humano. Entra a mano en la ventana.",
                    ))
                }
                EstadoPro::Fuera if inicio.elapsed() > limite => {
                    return Err(ErrorPro::new(
                        CodigoErrorPro::SinSesion,
                        "Nadie entró a Shalom Pro en la ventana a tiempo.",
                    ))
                }
                EstadoPro::Fuera => tokio::time::sleep(Duration::from_secs(2)).await,
            }
        }
    }

    /// Va a una pantalla y confirma que la sesión sigue abierta.
    async fn ir_dentro(&self, ruta: &str) -> R<()> {
        ir(&self.pagina, &self.url(ruta)).await?;
        match self.estado().await? {
            EstadoPro::Dentro => {
                let _: serde_json::Value = evaluar(&self.pagina, SCRIPT_CERRAR_AVISOS).await?;
                Ok(())
            }
            EstadoPro::Bloqueado => Err(ErrorPro::new(
                CodigoErrorPro::Bloqueado,
                "Shalom Pro rechazó el navegador o pidió verificar que eres humano.",
            )),
            EstadoPro::Fuera => Err(ErrorPro::new(
                CodigoErrorPro::SinSesion,
                "La sesión de Shalom Pro está cerrada: una persona tiene que entrar en la ventana.",
            )),
        }
    }

    async fn esperar_lectura(&self, script: &str) -> R<serde_json::Value> {
        let v = esperar_fase(&self.pagina, script, self.op.timeout).await?;
        if v.get("fase").and_then(|f| f.as_str()) == Some("esperando") {
            return Err(ErrorPro::new(
                CodigoErrorPro::CambioPagina,
                "La pantalla de Shalom Pro no mostró lo esperado a tiempo.",
            ));
        }
        Ok(v)
    }

    /// Las filas de «Envíos pendientes»: orden, código y el texto de la fila.
    pub async fn pendientes(&self) -> R<Vec<FilaPendiente>> {
        self.ir_dentro("/enviospendientes/list").await?;
        let v = self.esperar_lectura(SCRIPT_PENDIENTES).await?;
        serde_json::from_value(v["filas"].clone()).map_err(|e| ErrorPro::from(e.to_string()))
    }

    /// El PDF oficial del rótulo de una orden pendiente.
    pub async fn rotulo(&self, orden: &str) -> R<Vec<u8>> {
        if !(6..=12).contains(&orden.len()) || !orden.bytes().all(|b| b.is_ascii_digit()) {
            return Err(ErrorPro::new(
                CodigoErrorPro::Uso,
                "El N° de orden son solo números.",
            ));
        }
        self.pendientes().await?;
        let script = format!(
            "{AYUDA_JS}\n{}",
            SCRIPT_ROTULO.replace("__ORDEN__", &js(orden))
        );
        let v: serde_json::Value = evaluar_async(&self.pagina, &script).await?;
        match v["fase"].as_str() {
            Some("listo") => decodificar_base64(v["pdf"].as_str().unwrap_or("")),
            Some("no_encontrado") => Err(ErrorPro::new(
                CodigoErrorPro::NoEncontrado,
                format!("La orden {orden} no está en Envíos pendientes."),
            )),
            _ => Err(ErrorPro::new(
                CodigoErrorPro::CambioPagina,
                v["mensaje"]
                    .as_str()
                    .unwrap_or("No pude bajar el rótulo.")
                    .to_string(),
            )),
        }
    }

    async fn ir_por_menu(&self, patron: &str, que: &str) -> R<()> {
        self.ir_dentro("/home").await?;
        let script = format!(
            "{AYUDA_JS}\n{}",
            SCRIPT_MENU.replace("__PATRON__", &js(patron))
        );
        let v: serde_json::Value = evaluar_async(&self.pagina, &script).await?;
        if v["fase"] != "listo" {
            let opciones = v["opciones"]
                .as_array()
                .map(|o| {
                    o.iter()
                        .filter_map(|x| x.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            return Err(ErrorPro::new(
                CodigoErrorPro::NoEncontrado,
                format!("No encontré «{que}» en el menú de Shalom Pro. El menú tiene: {opciones}"),
            ));
        }
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let _ = self.pagina.wait_for_navigation().await;
        Ok(())
    }

    /// El historial de envíos (lo que muestre la sección «Historial»).
    pub async fn historial(&self) -> R<Vec<FilaTabla>> {
        self.ir_por_menu("historial", "Historial").await?;
        let v = self.esperar_lectura(SCRIPT_TABLA).await?;
        serde_json::from_value(v["filas"].clone()).map_err(|e| ErrorPro::from(e.to_string()))
    }

    /// Los comprobantes y documentos que ofrezca la cuenta.
    pub async fn comprobantes(&self) -> R<Vec<Documento>> {
        self.ir_por_menu("comprobante|facturaci|boleta", "Comprobantes")
            .await?;
        let v = self.esperar_lectura(SCRIPT_DOCUMENTOS).await?;
        serde_json::from_value(v["documentos"].clone()).map_err(|e| ErrorPro::from(e.to_string()))
    }

    /// La plantilla oficial de carga masiva (`.xlsx`) tal como la da Shalom Pro hoy.
    pub async fn plantilla(&self) -> R<Vec<u8>> {
        self.ir_dentro("/registromasivo").await?;
        tokio::time::sleep(Duration::from_millis(1200)).await;
        let script = format!("{AYUDA_JS}\n{SCRIPT_PLANTILLA}");
        let v: serde_json::Value = evaluar_async(&self.pagina, &script).await?;
        if v["fase"] != "listo" {
            return Err(ErrorPro::new(
                CodigoErrorPro::CambioPagina,
                v["mensaje"]
                    .as_str()
                    .unwrap_or("No pude bajar la plantilla.")
                    .to_string(),
            ));
        }
        decodificar_base64(v["xlsx"].as_str().unwrap_or(""))
    }

    async fn leer_aviso(&self, espera: Duration) -> R<Option<(String, String)>> {
        let v = esperar_fase(&self.pagina, SCRIPT_AVISO, espera).await?;
        if v["fase"] != "aviso" {
            return Ok(None);
        }
        let mensaje = [
            v["titulo"].as_str().unwrap_or(""),
            v["contenido"].as_str().unwrap_or(""),
        ]
        .iter()
        .filter(|s| !s.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(": ");
        Ok(Some((
            v["tipo"].as_str().unwrap_or("").to_string(),
            mensaje,
        )))
    }

    /// Sube un archivo de carga masiva (máximo 50 envíos) y lee la revisión con precios.
    /// Con `registrar`, además pulsa «Registrar envíos» (cuesta dinero) y devuelve las órdenes
    /// nuevas que aparecen en Envíos pendientes.
    pub async fn subir_lote(&self, xlsx: &[u8], registrar: bool) -> R<ResultadoLote> {
        let antes: Vec<String> = if registrar {
            self.pendientes()
                .await?
                .into_iter()
                .map(|f| f.orden)
                .collect()
        } else {
            Vec::new()
        };
        let carpeta = std::env::temp_dir().join(format!("shalom-kit-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).map_err(|e| ErrorPro::from(e.to_string()))?;
        let archivo = carpeta.join("carga-masiva.xlsx");
        std::fs::write(&archivo, xlsx).map_err(|e| ErrorPro::from(e.to_string()))?;

        self.ir_dentro("/registromasivo").await?;
        tokio::time::sleep(Duration::from_millis(1000)).await;
        poner_archivo(&self.pagina, "input[type=file]", &archivo.to_string_lossy()).await?;
        let _ = std::fs::remove_file(&archivo);

        let mut aviso = None;
        // Shalom muestra uno o dos avisos («Archivo válido», «Carga completada»).
        for _ in 0..3 {
            match self
                .leer_aviso(Duration::from_secs(if aviso.is_none() { 60 } else { 4 }))
                .await?
            {
                Some((tipo, mensaje)) => {
                    if tipo == "error" || tipo == "warning" {
                        return Err(ErrorPro::new(
                            CodigoErrorPro::Shalom,
                            format!("Shalom rechazó el archivo: {mensaje}"),
                        ));
                    }
                    aviso = Some(mensaje);
                    let _: serde_json::Value = evaluar(&self.pagina, SCRIPT_ACEPTAR_AVISO).await?;
                    tokio::time::sleep(Duration::from_millis(800)).await;
                }
                None => break,
            }
        }
        if !direccion(&self.pagina).await.contains("/review") {
            ir(&self.pagina, &self.url("/registromasivo/review")).await?;
        }
        let v = self.esperar_lectura(SCRIPT_REVISION).await?;
        let envios: Vec<EnvioEnRevision> = serde_json::from_value(v["envios"].clone())
            .map_err(|e| ErrorPro::from(e.to_string()))?;
        let total = v["total"].as_f64().or_else(|| {
            Some(envios.iter().filter_map(|e| e.precio).sum::<f64>()).filter(|t| *t > 0.0)
        });

        if !registrar {
            return Ok(ResultadoLote {
                envios,
                total,
                registrado: false,
                ordenes: Vec::new(),
                aviso,
            });
        }

        let b: serde_json::Value = evaluar(&self.pagina, SCRIPT_REGISTRAR).await?;
        if b["ok"] != true {
            return Err(ErrorPro::new(
                CodigoErrorPro::CambioPagina,
                "No encontré el botón «Registrar envíos».",
            ));
        }
        let mut texto_final = String::new();
        for _ in 0..3 {
            match self.leer_aviso(Duration::from_secs(30)).await? {
                Some((tipo, mensaje)) => {
                    if tipo == "error" {
                        return Err(ErrorPro::new(
                            CodigoErrorPro::Shalom,
                            format!("Shalom no registró los envíos: {mensaje}"),
                        ));
                    }
                    texto_final.push_str(&mensaje);
                    texto_final.push(' ');
                    let _: serde_json::Value = evaluar(&self.pagina, SCRIPT_ACEPTAR_AVISO).await?;
                    tokio::time::sleep(Duration::from_millis(800)).await;
                }
                None => break,
            }
        }
        let despues = self.pendientes().await?;
        let nuevas: Vec<&FilaPendiente> = despues
            .iter()
            .filter(|f| !antes.contains(&f.orden))
            .collect();
        let ordenes = nuevas
            .iter()
            .map(|f| OrdenRegistrada {
                orden: f.orden.clone(),
                codigo: f.codigo.clone(),
                documento: envios
                    .iter()
                    .filter_map(|e| e.documento.clone())
                    .find(|d| f.texto.contains(d.as_str())),
            })
            .collect::<Vec<_>>();
        // Si las filas no muestran el documento (Shalom lo enmascara), se cruza en orden.
        let ordenes =
            if ordenes.iter().all(|o| o.documento.is_none()) && ordenes.len() == envios.len() {
                ordenes
                    .into_iter()
                    .zip(envios.iter())
                    .map(|(mut o, e)| {
                        o.documento = e.documento.clone();
                        o
                    })
                    .collect()
            } else {
                ordenes
            };
        if ordenes.is_empty() {
            return Err(ErrorPro::new(
                CodigoErrorPro::Shalom,
                format!(
                    "Pulsé «Registrar envíos» pero no aparecieron órdenes nuevas en Envíos pendientes. Revisa la ventana. {}",
                    texto_final.trim()
                ),
            ));
        }
        Ok(ResultadoLote {
            envios,
            total,
            registrado: true,
            ordenes,
            aviso,
        })
    }

    /// Cambia la clave de recojo de una orden pendiente.
    pub async fn cambiar_clave(&self, orden: &str, clave: &str) -> R<()> {
        clave_valida(clave).map_err(|m| ErrorPro::new(CodigoErrorPro::Uso, m))?;
        self.pendientes().await?;
        let script = |en_detalle: bool| {
            format!(
                "{AYUDA_JS}\n{}",
                SCRIPT_CLAVE
                    .replace("__ORDEN__", &js(orden))
                    .replace("__CLAVE__", &js(clave))
                    .replace("__EN_DETALLE__", if en_detalle { "true" } else { "false" })
            )
        };
        let mut v: Fase = evaluar_async(&self.pagina, &script(false)).await?;
        if v.fase == "ir_detalle" {
            tokio::time::sleep(Duration::from_millis(2000)).await;
            let _ = self.pagina.wait_for_navigation().await;
            v = evaluar_async(&self.pagina, &script(true)).await?;
        }
        match v.fase.as_str() {
            "listo" => {}
            "no_encontrado" => {
                return Err(ErrorPro::new(
                    CodigoErrorPro::NoEncontrado,
                    format!("La orden {orden} no está en Envíos pendientes."),
                ))
            }
            _ => return Err(ErrorPro::new(CodigoErrorPro::CambioPagina, v.mensaje)),
        }
        match self.leer_aviso(Duration::from_secs(8)).await? {
            Some((tipo, mensaje)) if tipo == "error" || tipo == "warning" => Err(ErrorPro::new(
                CodigoErrorPro::Shalom,
                format!("Shalom no cambió la clave: {mensaje}"),
            )),
            Some(_) => {
                let _: serde_json::Value = evaluar(&self.pagina, SCRIPT_ACEPTAR_AVISO).await?;
                Ok(())
            }
            None => Ok(()),
        }
    }

    /// Lo que se ve en la pantalla actual (o en `ruta`): menú, botones y campos.
    pub async fn explorar(&self, ruta: Option<&str>) -> R<serde_json::Value> {
        if let Some(r) = ruta {
            self.ir_dentro(r).await?;
        }
        Ok(evaluar(&self.pagina, SCRIPT_EXPLORAR).await?)
    }

    /// Guarda la página actual (HTML y captura) para ajustar los scripts.
    pub async fn diagnostico(&self, carpeta: &Path) -> R<PathBuf> {
        std::fs::create_dir_all(carpeta).map_err(|e| ErrorPro::from(e.to_string()))?;
        let marca = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let html = self
            .pagina
            .content()
            .await
            .map_err(|e| ErrorPro::from(e.to_string()))?;
        let ruta = carpeta.join(format!("pro-{marca}.html"));
        std::fs::write(&ruta, html).map_err(|e| ErrorPro::from(e.to_string()))?;
        if let Ok(png) = self
            .pagina
            .screenshot(
                ScreenshotParams::builder()
                    .format(CaptureScreenshotFormat::Png)
                    .build(),
            )
            .await
        {
            let _ = std::fs::write(carpeta.join(format!("pro-{marca}.png")), png);
        }
        Ok(ruta)
    }

    pub async fn cerrar(self) {
        self.nav.cerrar().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saca_numeros_de_orden_de_un_aviso() {
        assert_eq!(
            ordenes_en_texto("N° de registro: V391 - 104167642 y V391 - 104167643"),
            vec!["104167642", "104167643"]
        );
        assert!(ordenes_en_texto("Clave 9812").is_empty());
    }

    #[test]
    fn revisa_la_clave_antes_de_abrir_chrome() {
        assert!(clave_valida("1234").is_err());
        assert!(clave_valida("9812").is_ok());
    }
}
