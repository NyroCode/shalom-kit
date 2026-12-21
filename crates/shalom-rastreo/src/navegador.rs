//! Abrir Chrome y conversar con las páginas. Lo usan el rastreo, la tarifa real, el
//! catálogo oficial de agencias y Shalom Pro.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use chromiumoxide::browser::{Browser, BrowserConfig};
use chromiumoxide::cdp::browser_protocol::dom::SetFileInputFilesParams;
use chromiumoxide::cdp::browser_protocol::network::SetUserAgentOverrideParams;
use chromiumoxide::Page;
use futures::StreamExt;
use serde::de::DeserializeOwned;
use tokio::task::JoinHandle;

#[derive(Debug, Clone, Default)]
pub struct OpcionesNavegador {
    /// Ruta a Chrome. Si falta, se busca uno instalado (o la variable `CHROME`).
    pub chrome: Option<String>,
    /// Mostrar la ventana. Shalom Pro siempre la muestra: ahí entra la persona.
    pub con_ventana: bool,
    /// Carpeta del perfil de Chrome. Con perfil, la sesión de Shalom Pro sobrevive
    /// aunque se cierre el programa (la guarda Chrome, no shalom-kit).
    pub perfil: Option<PathBuf>,
}

impl OpcionesNavegador {
    pub fn desde_entorno() -> Self {
        Self {
            chrome: std::env::var("CHROME").ok(),
            ..Self::default()
        }
    }
}

pub struct Navegador {
    pub navegador: Browser,
    tarea: JoinHandle<()>,
    agente_usuario: Option<String>,
    temporal: Option<PathBuf>,
}

impl Navegador {
    pub async fn abrir(op: &OpcionesNavegador) -> Result<Self, String> {
        let mut cfg = BrowserConfig::builder()
            .no_sandbox()
            .arg("--disable-gpu")
            .arg("--lang=es-PE");
        if op.con_ventana {
            cfg = cfg.with_head();
        }
        if let Some(ruta) = &op.chrome {
            cfg = cfg.chrome_executable(ruta);
        }
        // Sin perfil propio, cada Chrome usa una carpeta temporal suya: así pueden abrirse
        // varios a la vez sin pisarse, y no queda nada guardado al cerrar.
        let temporal = if op.perfil.is_none() {
            static CONTADOR: std::sync::atomic::AtomicUsize =
                std::sync::atomic::AtomicUsize::new(0);
            let n = CONTADOR.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Some(std::env::temp_dir().join(format!("shalom-kit-chrome-{}-{n}", std::process::id())))
        } else {
            None
        };
        if let Some(perfil) = op.perfil.as_ref().or(temporal.as_ref()) {
            std::fs::create_dir_all(perfil)
                .map_err(|e| format!("No pude crear la carpeta del perfil: {e}"))?;
            cfg = cfg.user_data_dir(perfil);
        }
        let cfg = cfg.build().map_err(|e| {
            format!(
                "No encontré Chrome: {e}. Instálalo o indica la ruta con CHROME=/ruta/a/chrome."
            )
        })?;
        let (navegador, mut manejador) = Browser::launch(cfg)
            .await
            .map_err(|e| format!("No pude abrir Chrome: {e}"))?;
        let tarea = tokio::spawn(async move { while manejador.next().await.is_some() {} });
        // Algunas páginas de Shalom rechazan el navegador si dice "HeadlessChrome".
        let agente_usuario = navegador
            .version()
            .await
            .ok()
            .map(|v| v.user_agent.replace("HeadlessChrome", "Chrome"));
        Ok(Self {
            navegador,
            tarea,
            agente_usuario,
            temporal,
        })
    }

    /// Abre una pestaña nueva con la dirección dada.
    pub async fn pagina(&self, url: &str) -> Result<Page, String> {
        let pagina = self
            .navegador
            .new_page("about:blank")
            .await
            .map_err(|e| format!("No pude abrir una pestaña: {e}"))?;
        if let Some(ua) = &self.agente_usuario {
            let _ = pagina
                .set_user_agent(SetUserAgentOverrideParams::new(ua.clone()))
                .await;
        }
        ir(&pagina, url).await?;
        Ok(pagina)
    }

    pub async fn cerrar(mut self) {
        let _ = self.navegador.close().await;
        let _ = self.navegador.wait().await;
        self.tarea.abort();
        if let Some(t) = &self.temporal {
            let _ = std::fs::remove_dir_all(t);
        }
    }
}

/// Lleva la pestaña a otra dirección.
pub async fn ir(pagina: &Page, url: &str) -> Result<(), String> {
    pagina
        .goto(url)
        .await
        .map_err(|e| format!("No abrió {url}: {e}"))?;
    let _ = pagina.wait_for_navigation().await;
    Ok(())
}

/// La dirección en la que está la pestaña ahora.
pub async fn direccion(pagina: &Page) -> String {
    pagina.url().await.ok().flatten().unwrap_or_default()
}

/// Errores que solo dicen "la página estaba cambiando de dirección": se puede reintentar.
fn es_transitorio(e: &str) -> bool {
    let e = e.to_lowercase();
    e.contains("context") || e.contains("navigated") || e.contains("target closed")
}

/// Corre un script sin efectos (solo lee) que devuelve un texto JSON y lo convierte.
/// Si la página estaba cambiando de dirección, lo vuelve a intentar.
pub async fn evaluar<T: DeserializeOwned>(pagina: &Page, script: &str) -> Result<T, String> {
    let mut intento = 0;
    loop {
        let r = pagina.evaluate(script).await;
        let crudo: String = match r {
            Ok(v) => v
                .into_value()
                .map_err(|e| format!("Respuesta inesperada de la página: {e}"))?,
            Err(e) if intento < 20 && es_transitorio(&e.to_string()) => {
                intento += 1;
                tokio::time::sleep(Duration::from_millis(300)).await;
                continue;
            }
            Err(e) => return Err(format!("La página no respondió: {e}")),
        };
        return serde_json::from_str(&crudo)
            .map_err(|e| format!("Respuesta inesperada de la página: {e}"));
    }
}

/// Corre un script que puede devolver una promesa (con `await`) y devuelve texto JSON.
pub async fn evaluar_async<T: DeserializeOwned>(pagina: &Page, script: &str) -> Result<T, String> {
    let r = pagina
        .evaluate_function(format!("async () => {{ {script} }}"))
        .await
        .map_err(|e| format!("La página no respondió: {e}"))?;
    let crudo: String = r
        .into_value()
        .map_err(|e| format!("Respuesta inesperada de la página: {e}"))?;
    serde_json::from_str(&crudo).map_err(|e| format!("Respuesta inesperada de la página: {e}"))
}

/// Repite un script hasta que su JSON traiga `"fase"` distinta de `"esperando"`.
pub async fn esperar_fase(
    pagina: &Page,
    script: &str,
    timeout: Duration,
) -> Result<serde_json::Value, String> {
    let inicio = Instant::now();
    loop {
        let v: serde_json::Value = evaluar(pagina, script).await?;
        if v.get("fase").and_then(|f| f.as_str()) != Some("esperando") {
            return Ok(v);
        }
        if inicio.elapsed() > timeout {
            return Ok(v);
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
}

/// Pone un archivo en el primer `<input type=file>` que coincida con `selector`.
pub async fn poner_archivo(pagina: &Page, selector: &str, ruta: &str) -> Result<(), String> {
    let campo = pagina
        .find_element(selector)
        .await
        .map_err(|_| "No encontré dónde subir el archivo: Shalom cambió su página.".to_string())?;
    let params = SetFileInputFilesParams::builder()
        .file(ruta)
        .backend_node_id(campo.backend_node_id)
        .build()
        .map_err(|e| e.to_string())?;
    pagina
        .execute(params)
        .await
        .map_err(|e| format!("No pude poner el archivo: {e}"))?;
    Ok(())
}

/// Convierte un texto JS en un literal seguro para pegarlo dentro de un script.
pub fn js(texto: &str) -> String {
    serde_json::to_string(texto).unwrap_or_else(|_| "\"\"".into())
}

/// Funciones de ayuda que se pegan al inicio de los scripts.
pub const AYUDA_JS: &str = r#"
const norm = (t) => (t || '').normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().replace(/\s+/g, ' ').trim();
const texto = (el) => (el ? (el.innerText || el.textContent || '').replace(/\s+/g, ' ').trim() : '');
const visible = (el) => !!el && !!(el.offsetWidth || el.offsetHeight || el.getClientRects().length);
const poner = (el, v) => {
  const proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, v);
  el.dispatchEvent(new Event('input', { bubbles: true }));
  el.dispatchEvent(new Event('change', { bubbles: true }));
};
const dormir = (ms) => new Promise((r) => setTimeout(r, ms));
const aBase64 = (buf) => { let s = ''; const b = new Uint8Array(buf); for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode.apply(null, b.subarray(i, i + 0x8000)); return btoa(s); };
"#;
