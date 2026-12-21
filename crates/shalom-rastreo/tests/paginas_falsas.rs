//! Pruebas con Chrome real contra copias locales de las páginas de Shalom: la calculadora de
//! tarifas, el buscador de agencias y Shalom Pro. Las copias tienen la misma forma (clases,
//! textos, avisos) que las páginas reales vistas en diciembre de 2026.
//! Si no hay Chrome (variable CHROME), las pruebas se saltan.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use shalom_rastreo::agencias_oficiales::{agencias_oficiales, OpcionesAgencias};
use shalom_rastreo::navegador::{evaluar_async, OpcionesNavegador};
use shalom_rastreo::pro::{CodigoErrorPro, OpcionesPro, SesionPro};
use shalom_rastreo::tarifa_real::{cotizar_en_shalom, OpcionesTarifa};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TARIFAS: &str = include_str!("paginas/tarifas.html");

const AGENCIAS: &str = include_str!("paginas/agencias.html");

fn pagina(cuerpo: &str) -> String {
    format!(
        r#"<!doctype html><html><head><title>Shalom Pro</title></head><body>
<nav><div class="figma-dropdown-item" onclick="location='/historial'">Historial de envíos</div><div class="figma-dropdown-item" onclick="location='/comprobantes'">Comprobantes</div></nav>
{cuerpo}
<div class="loyalty-popup"><button class="popup-close" onclick="this.parentElement.remove()">x</button></div>
<script>
function aviso(tipo, titulo, contenido, alAceptar) {{
  const c = document.createElement('div'); c.className = 'swal2-container swal2-shown';
  c.innerHTML = `<div class="swal2-icon swal2-${{tipo}}" style="display:flex">!</div><h2 class="swal2-title">${{titulo}}</h2><div id="swal2-content">${{contenido}}</div><button class="swal2-confirm">OK</button>`;
  c.querySelector('.swal2-confirm').onclick = () => {{ c.remove(); if (alAceptar) alAceptar(); }};
  document.body.appendChild(c);
}}
</script></body></html>"#
    )
}

#[derive(Default)]
struct EstadoPro {
    sesion: bool,
    pendientes: Vec<(String, String, String)>,
    claves: HashMap<String, String>,
    subidos: usize,
}

fn responder(
    estado: &Arc<Mutex<EstadoPro>>,
    metodo: &str,
    ruta: &str,
    cookie: bool,
    cuerpo: &str,
) -> (u16, &'static str, Vec<u8>, Option<String>) {
    let html = |s: String| (200, "text/html; charset=utf-8", s.into_bytes(), None);
    let ruta_sin_q = ruta.split('?').next().unwrap_or("");
    if ruta_sin_q.starts_with("/tarifas") {
        return html(TARIFAS.to_string());
    }
    if ruta_sin_q == "/agencias" {
        return html(AGENCIAS.to_string());
    }
    let mut e = estado.lock().unwrap();
    let dentro = e.sesion && cookie;
    match (metodo, ruta_sin_q) {
        ("POST", "/login") => {
            e.sesion = true;
            (303, "text/html", Vec::new(), Some("sesion=1; Path=/; Max-Age=86400".into()))
        }
        ("GET", "/login") => html(pagina(r#"<form id="formLogin" method="post" action="/login"><input type="email" name="email"><input type="password" name="password"><button type="submit">Iniciar sesión</button></form>"#)),
        _ if !dentro => (303, "text/html", b"/login".to_vec(), None),
        ("GET", "/home") => html(pagina("<h1>Bienvenido</h1>")),
        ("GET", "/enviospendientes/list") => {
            let filas: String = e
                .pendientes
                .iter()
                .map(|(o, c, doc)| format!(r#"<div class="shipment-row"><span class="order-number">N° {o}</span><span class="code-value">{c}</span><span>DNI {doc}</span><button class="btn-download-label" onclick="window.open('/rotulo/pdf/{o}')">Rótulo</button><button onclick="abrirClave('{o}')">Cambiar clave</button></div>"#))
                .collect();
            let vacio = if e.pendientes.is_empty() { "<p>No tienes envíos pendientes</p>" } else { "" };
            html(pagina(&format!(r#"{filas}{vacio}
<div id="modal"></div>
<script>
function abrirClave(o) {{
  const m = document.getElementById('modal'); let v = '';
  m.innerHTML = '<div class="input-key">' + [1,2,3,4,5,6,7,8,9,0].map((d) => '<button class="btn-outline-default">' + d + '</button>').join('') + '</div><button id="g">Guardar</button>';
  m.querySelectorAll('.btn-outline-default').forEach((b) => b.onclick = () => {{ v += b.textContent; }});
  document.getElementById('g').onclick = () => fetch('/clave', {{ method: 'POST', body: o + ':' + v }}).then((r) => r.text()).then((t) => aviso(t === 'ok' ? 'success' : 'error', t === 'ok' ? 'Clave actualizada' : 'Error', t));
}}
</script>"#)))
        }
        ("POST", "/clave") => {
            let (o, c) = cuerpo.split_once(':').unwrap_or(("", ""));
            if c.len() == 4 {
                e.claves.insert(o.to_string(), c.to_string());
                (200, "text/plain", b"ok".to_vec(), None)
            } else {
                (200, "text/plain", b"clave incompleta".to_vec(), None)
            }
        }
        ("GET", r) if r.starts_with("/rotulo/pdf/") => (200, "application/pdf", format!("%PDF-1.4\n% rotulo {}\n%%EOF", &r[12..]).into_bytes(), None),
        ("GET", "/registromasivo") => html(pagina(r#"<a href="/plantilla.xlsx">Descargar plantilla</a><input type="file" accept=".xls,.xlsx" id="f">
<script>document.getElementById('f').onchange = (ev) => { const n = ev.target.files.length; fetch('/subido', { method: 'POST' }).then(() => aviso('success', 'Archivo válido', n + ' archivo', () => aviso('success', 'Carga completada', '', () => { location = '/registromasivo/review'; }))); };</script>"#)),
        ("POST", "/subido") => {
            e.subidos += 1;
            (200, "text/plain", b"ok".to_vec(), None)
        }
        ("GET", "/plantilla.xlsx") => (200, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", b"PK\x03\x04plantilla-falsa".to_vec(), None),
        ("GET", "/registromasivo/review") => html(pagina(r#"<div class="shipment-card">1 · Zamacola → Av Antonio Lorena · Rosa Quispe · DNI 45678912 · Cel 987654321 · PAQUETE S · S/ 12.00</div>
<div class="shipment-card">2 · Zamacola → Tica Tica · Ana Mamani · DNI 45678913 · PAQUETE M · S/ 14.00</div>
<button onclick="fetch('/registrar', { method: 'POST' }).then(() => aviso('success', 'Envíos registrados', '2 envíos registrados'))">Registrar envíos</button>"#)),
        ("POST", "/registrar") => {
            e.pendientes.push(("104167650".into(), "7KQX".into(), "45678912".into()));
            e.pendientes.push(("104167651".into(), "8MWR".into(), "45678913".into()));
            (200, "text/plain", b"ok".to_vec(), None)
        }
        ("GET", "/historial") => html(pagina("<table><tbody><tr><td>104100001</td><td>Entregado</td><td>S/ 12.00</td></tr><tr><td>104100002</td><td>En tránsito</td><td>S/ 14.00</td></tr></tbody></table>")),
        ("GET", "/comprobantes") => html(pagina(r#"<table><tbody><tr><td>B001-123</td><td><a href="/docs/B001-123.pdf">Descargar</a></td></tr></tbody></table>"#)),
        _ => (404, "text/plain", b"no".to_vec(), None),
    }
}

async fn servir(estado: Arc<Mutex<EstadoPro>>) -> String {
    let oyente = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dir = oyente.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = oyente.accept().await else {
                break;
            };
            let estado = estado.clone();
            tokio::spawn(async move {
                let mut b = vec![0u8; 65536];
                let n = s.read(&mut b).await.unwrap_or(0);
                let pedido = String::from_utf8_lossy(&b[..n]).to_string();
                let primera = pedido.lines().next().unwrap_or("");
                let mut partes = primera.split(' ');
                let metodo = partes.next().unwrap_or("").to_string();
                let ruta = partes.next().unwrap_or("/").to_string();
                let cookie = pedido.lines().any(|l| {
                    l.to_ascii_lowercase().starts_with("cookie:") && l.contains("sesion=1")
                });
                let cuerpo = pedido.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
                let (codigo, tipo, datos, set_cookie) =
                    responder(&estado, &metodo, &ruta, cookie, &cuerpo);
                let extra = match (codigo, set_cookie) {
                    (303, Some(c)) => format!("location: /home\r\nset-cookie: {c}\r\n"),
                    (303, None) => format!("location: {}\r\n", String::from_utf8_lossy(&datos)),
                    _ => String::new(),
                };
                let cuerpo = if codigo == 303 { Vec::new() } else { datos };
                let cab = format!("HTTP/1.1 {codigo} OK\r\ncontent-type: {tipo}\r\ncontent-length: {}\r\n{extra}connection: close\r\n\r\n", cuerpo.len());
                let _ = s.write_all(cab.as_bytes()).await;
                let _ = s.write_all(&cuerpo).await;
            });
        }
    });
    format!("http://{dir}")
}

fn chrome() -> Option<OpcionesNavegador> {
    let ruta = std::env::var("CHROME")
        .ok()
        .filter(|r| std::path::Path::new(r).exists())?;
    Some(OpcionesNavegador {
        chrome: Some(ruta),
        ..Default::default()
    })
}

#[tokio::test]
async fn cotiza_en_la_calculadora_con_forma_de_shalom() {
    let Some(nav) = chrome() else {
        eprintln!("Sin CHROME: prueba saltada.");
        return;
    };
    let base = servir(Arc::default()).await;
    let op = OpcionesTarifa {
        navegador: nav,
        url: format!("{base}/tarifas/"),
        timeout: Duration::from_secs(40),
    };
    let c = cotizar_en_shalom("Arequipa", "Cusco", false, &op)
        .await
        .unwrap();
    assert_eq!(c.origen_elegido, "AV PARRA 379");
    assert_eq!(c.destino_elegido, "AV ANTONIO LORENA");
    assert_eq!(c.tiempo.as_deref(), Some("3 días"));
    let nombres: Vec<&str> = c.precios.iter().map(|p| p.paquete.as_str()).collect();
    assert_eq!(
        nombres,
        [
            "SOBRE",
            "PAQUETE XXS",
            "PAQUETE XS",
            "PAQUETE S",
            "PAQUETE M",
            "PAQUETE L",
            "OTRA MEDIDA"
        ]
    );
    let s = c.precios.iter().find(|p| p.paquete == "PAQUETE S").unwrap();
    assert_eq!(s.precio, 12.0);
    assert_eq!(s.precio_kilo, Some(1.0));
    assert_eq!(s.medidas.as_deref(), Some("20 x 13 x 12 cm Peso máx. 2 kg"));

    let c = cotizar_en_shalom("zamacola", "tica tica", true, &op)
        .await
        .unwrap();
    assert_eq!(c.origen_elegido, "ZAMACOLA");
    assert_eq!(c.servicio, "aereo");
    assert_eq!(
        c.precios
            .iter()
            .find(|p| p.paquete == "PAQUETE S")
            .unwrap()
            .precio,
        17.0
    );

    let e = cotizar_en_shalom("Narnia", "Cusco", false, &op)
        .await
        .unwrap_err();
    assert!(e.contains("no ofreció"), "{e}");
}

#[tokio::test]
async fn lee_el_catalogo_oficial_por_departamento() {
    let Some(nav) = chrome() else {
        eprintln!("Sin CHROME: prueba saltada.");
        return;
    };
    let base = servir(Arc::default()).await;
    let op = OpcionesAgencias {
        navegador: nav,
        url: format!("{base}/agencias"),
        departamentos: vec!["arequipa".into(), "Cusco".into()],
        ..Default::default()
    };
    let c = agencias_oficiales(&op).await.unwrap();
    assert_eq!(c.total, 4, "{:?}", c.agencias);
    let z = c.agencias.iter().find(|a| a.nombre == "Zamacola").unwrap();
    assert_eq!(
        (z.departamento.as_str(), z.distrito.as_str()),
        ("Arequipa", "Cerro Colorado")
    );
    let l = c
        .agencias
        .iter()
        .find(|a| a.nombre == "Av Antonio Lorena")
        .unwrap();
    assert_eq!(l.departamento, "Cusco");
    assert!(op.departamentos.len() == 2);
}

#[tokio::test]
async fn shalom_pro_con_la_sesion_que_abre_una_persona() {
    let Some(nav) = chrome() else {
        eprintln!("Sin CHROME: prueba saltada.");
        return;
    };
    let estado: Arc<Mutex<EstadoPro>> = Arc::default();
    let base = servir(estado.clone()).await;
    let perfil = std::env::temp_dir().join(format!("shalom-kit-prueba-pro-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&perfil);
    let op = OpcionesPro {
        navegador: OpcionesNavegador {
            perfil: Some(perfil.clone()),
            ..nav
        },
        base: base.clone(),
        timeout: Duration::from_secs(15),
    };
    let s = SesionPro::abrir(&op).await.unwrap();

    // Sin sesión: los trabajos dicen que falta entrar.
    let e = s.pendientes().await.unwrap_err();
    assert_eq!(e.codigo, CodigoErrorPro::SinSesion);

    // La "persona" entra en la ventana (aquí lo simula la prueba en la página falsa).
    let espera = s.esperar_ingreso(Duration::from_secs(20));
    let persona = async {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let _: serde_json::Value = evaluar_async(
            s.pagina(),
            "document.querySelector('#formLogin').submit(); return '{}';",
        )
        .await
        .unwrap_or_default();
    };
    let (r, _) = tokio::join!(espera, persona);
    r.unwrap();

    assert!(s.pendientes().await.unwrap().is_empty());
    let plantilla = s.plantilla().await.unwrap();
    assert!(plantilla.starts_with(b"PK"));

    // Subir sin registrar: queda en la revisión con precios.
    let r = s.subir_lote(b"PK\x03\x04archivo", false).await.unwrap();
    assert!(!r.registrado);
    assert_eq!(r.envios.len(), 2);
    assert_eq!(r.envios[0].documento.as_deref(), Some("45678912"));
    assert_eq!(r.total, Some(26.0));
    assert!(estado.lock().unwrap().pendientes.is_empty());

    // Registrar: aparecen las órdenes nuevas, cruzadas por documento.
    let r = s.subir_lote(b"PK\x03\x04archivo", true).await.unwrap();
    assert!(r.registrado);
    assert_eq!(r.ordenes.len(), 2);
    assert_eq!(r.ordenes[0].orden, "104167650");
    assert_eq!(r.ordenes[0].codigo, "7KQX");
    assert_eq!(r.ordenes[0].documento.as_deref(), Some("45678912"));

    let pdf = s.rotulo("104167650").await.unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    assert_eq!(
        s.rotulo("999999999").await.unwrap_err().codigo,
        CodigoErrorPro::NoEncontrado
    );

    s.cambiar_clave("104167651", "9812").await.unwrap();
    assert_eq!(
        estado
            .lock()
            .unwrap()
            .claves
            .get("104167651")
            .map(String::as_str),
        Some("9812")
    );
    assert_eq!(
        s.cambiar_clave("104167651", "1234")
            .await
            .unwrap_err()
            .codigo,
        CodigoErrorPro::Uso
    );

    let h = s.historial().await.unwrap();
    assert_eq!(h.len(), 2);
    assert_eq!(h[0].columnas[1], "Entregado");
    let d = s.comprobantes().await.unwrap();
    assert!(d[0].enlace.ends_with("/docs/B001-123.pdf"));

    let x = s.explorar(None).await.unwrap();
    assert!(x["menu"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m == "Comprobantes"));

    s.cerrar().await;
    // La sesión vive en el perfil de Chrome: al abrir de nuevo sigue dentro sin pedir nada.
    let s = SesionPro::abrir(&op).await.unwrap();
    assert_eq!(s.pendientes().await.unwrap().len(), 2);
    s.cerrar().await;
    let _ = std::fs::remove_dir_all(&perfil);
}
