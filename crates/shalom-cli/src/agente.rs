//! `shalom-kit agente`: hace en la PC de la tienda, con Chrome, los trabajos que piden la
//! API o Claude (rastrear, tarifa real, agencias oficiales y Shalom Pro). Ver docs/agente.md.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use base64::Engine;
use serde_json::{json, Value};
use shalom_core::{validar, Agencia, EstadoEnvio, Pedido};
use shalom_rastreo::pro::{CodigoErrorPro, ErrorPro, EstadoPro, OpcionesPro, SesionPro};
use shalom_rastreo::{agencias_oficiales, tarifa_real};

pub struct OpcionesAgente {
    pub api: String,
    pub token: String,
    pub pro: bool,
    pub permitir_registrar: bool,
    pub vigilar_cada: Option<u64>,
    pub plantilla: Option<PathBuf>,
    pub origen: Option<String>,
    pub con_ventana: bool,
    pub perfil: Option<PathBuf>,
}

struct Agente {
    op: OpcionesAgente,
    base: String,
    auth: String,
    rt: tokio::runtime::Runtime,
    pro: Option<SesionPro>,
    pro_dentro: bool,
}

/// Un trabajo terminado: el resultado, o el error con su código.
type Respuesta = Result<Value, (String, &'static str)>;

fn codigo_pro(c: CodigoErrorPro) -> &'static str {
    match c {
        CodigoErrorPro::SinSesion => "sin_sesion",
        CodigoErrorPro::Bloqueado => "bloqueado",
        CodigoErrorPro::NoEncontrado => "no_encontrado",
        CodigoErrorPro::CambioPagina => "cambio_pagina",
        CodigoErrorPro::Uso => "uso",
        CodigoErrorPro::Shalom => "shalom",
    }
}

fn de_pro(e: ErrorPro) -> (String, &'static str) {
    (e.mensaje, codigo_pro(e.codigo))
}

fn texto(d: &Value, k: &str) -> String {
    d.get(k)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

/// Estados en los que vale la pena volver a rastrear una guía.
fn por_vigilar(p: &Pedido) -> bool {
    p.guia.is_some()
        && matches!(
            p.estado,
            EstadoEnvio::GuiaCreada
                | EstadoEnvio::EnOrigen
                | EstadoEnvio::EnTransito
                | EstadoEnvio::EnDestino
        )
}

impl Agente {
    fn get(&self, ruta: &str) -> Result<ureq::Response, String> {
        ureq::get(&format!("{}{ruta}", self.base))
            .set("Authorization", &self.auth)
            .timeout(Duration::from_secs(30))
            .call()
            .map_err(|e| format!("La API no respondió en {ruta}: {e}"))
    }

    fn pedidos(&self) -> Result<Vec<Pedido>, String> {
        self.get("/api/pedidos")?
            .into_json()
            .map_err(|e| format!("La API no devolvió pedidos: {e}"))
    }

    fn catalogo(&self) -> Result<Vec<Agencia>, String> {
        self.get("/api/agencias")?
            .into_json()
            .map_err(|e| format!("La API no devolvió el catálogo: {e}"))
    }

    fn opciones_rastreo(&self) -> shalom_rastreo::Opciones {
        shalom_rastreo::Opciones {
            con_ventana: self.op.con_ventana,
            ..Default::default()
        }
    }

    /// Mira si la sesión de Shalom Pro sigue abierta (sin tocar nada en la ventana).
    fn revisar_pro(&mut self) {
        self.pro_dentro = match &self.pro {
            Some(s) => matches!(self.rt.block_on(s.estado()), Ok(EstadoPro::Dentro)),
            None => false,
        };
    }

    fn abrir_pro(&mut self) -> Result<(), String> {
        let mut op = OpcionesPro::default();
        if let Some(p) = &self.op.perfil {
            op.navegador.perfil = Some(p.clone());
        }
        let s = self
            .rt
            .block_on(SesionPro::abrir(&op))
            .map_err(|e| e.mensaje)?;
        if !matches!(self.rt.block_on(s.estado()), Ok(EstadoPro::Dentro)) {
            println!(
                "Se abrió Chrome en Shalom Pro. Una persona de la tienda tiene que entrar ahí con su correo y su contraseña.\n\
                 shalom-kit no ve ni guarda la contraseña: solo usa la sesión que queda abierta en esa ventana."
            );
        }
        match self
            .rt
            .block_on(s.esperar_ingreso(Duration::from_secs(600)))
        {
            Ok(()) => println!("Sesión de Shalom Pro abierta."),
            Err(e) => println!(
                "{} Los trabajos de Shalom Pro esperarán a que alguien entre.",
                e.mensaje
            ),
        }
        self.pro = Some(s);
        self.revisar_pro();
        Ok(())
    }

    fn exigir_pro(&mut self) -> Result<(), (String, &'static str)> {
        if self.pro.is_none() {
            return Err((
                "El agente se inició sin --pro: no tiene ventana de Shalom Pro.".into(),
                "sin_sesion",
            ));
        }
        self.revisar_pro();
        if !self.pro_dentro {
            println!(
                "La sesión de Shalom Pro está cerrada: entra de nuevo en la ventana de Chrome."
            );
            return Err((
                "La sesión de Shalom Pro está cerrada: una persona tiene que entrar en la ventana del agente.".into(),
                "sin_sesion",
            ));
        }
        Ok(())
    }

    fn hacer(&mut self, tipo: &str, d: &Value) -> Respuesta {
        let b64 = base64::engine::general_purpose::STANDARD;
        match tipo {
            "rastrear" => {
                let r = self.rt.block_on(shalom_rastreo::rastrear(
                    &texto(d, "numero"),
                    &texto(d, "codigo"),
                    &self.opciones_rastreo(),
                ));
                Ok(serde_json::to_value(r).unwrap_or_default())
            }
            "rastrear_lote" => {
                let guias: Vec<(String, String)> = d["guias"]
                    .as_array()
                    .map(|g| {
                        g.iter()
                            .map(|x| (texto(x, "numero"), texto(x, "codigo")))
                            .collect()
                    })
                    .unwrap_or_default();
                let res = self.rt.block_on(shalom_rastreo::rastrear_lote(
                    &guias,
                    &self.opciones_rastreo(),
                ));
                Ok(
                    json!({ "guias": res.into_iter().map(|(n, c, r)| json!({ "numero": n, "codigo": c, "resultado": r })).collect::<Vec<_>>() }),
                )
            }
            "cotizar_shalom" => {
                let mut op = tarifa_real::OpcionesTarifa::default();
                op.navegador.con_ventana = self.op.con_ventana;
                let aereo = d["aereo"].as_bool().unwrap_or(false);
                self.rt
                    .block_on(tarifa_real::cotizar_en_shalom(
                        &texto(d, "origen"),
                        &texto(d, "destino"),
                        aereo,
                        &op,
                    ))
                    .map(|c| serde_json::to_value(c).unwrap_or_default())
                    .map_err(|m| (m, "sin_respuesta"))
            }
            "agencias_oficiales" => {
                let mut op = agencias_oficiales::OpcionesAgencias::default();
                op.navegador.con_ventana = self.op.con_ventana;
                self.rt
                    .block_on(agencias_oficiales::agencias_oficiales(&op))
                    .map(|c| serde_json::to_value(c).unwrap_or_default())
                    .map_err(|m| (m, "sin_respuesta"))
            }
            "pro_pendientes" => {
                self.exigir_pro()?;
                let s = self.pro.as_ref().expect("con sesión");
                let filas = self.rt.block_on(s.pendientes()).map_err(de_pro)?;
                Ok(json!({ "filas": filas }))
            }
            "pro_historial" => {
                self.exigir_pro()?;
                let s = self.pro.as_ref().expect("con sesión");
                let filas = self.rt.block_on(s.historial()).map_err(de_pro)?;
                Ok(json!({ "filas": filas }))
            }
            "pro_comprobantes" => {
                self.exigir_pro()?;
                let s = self.pro.as_ref().expect("con sesión");
                let docs = self.rt.block_on(s.comprobantes()).map_err(de_pro)?;
                Ok(json!({ "documentos": docs }))
            }
            "pro_rotulo" => {
                let orden = texto(d, "orden");
                self.exigir_pro()?;
                let s = self.pro.as_ref().expect("con sesión");
                let pdf = self.rt.block_on(s.rotulo(&orden)).map_err(de_pro)?;
                Ok(json!({ "orden": orden, "pdf_base64": b64.encode(pdf) }))
            }
            "pro_cambiar_clave" => {
                let orden = texto(d, "orden");
                self.exigir_pro()?;
                let s = self.pro.as_ref().expect("con sesión");
                self.rt
                    .block_on(s.cambiar_clave(&orden, &texto(d, "clave")))
                    .map_err(de_pro)?;
                Ok(json!({ "orden": orden, "ok": true }))
            }
            "pro_subir_lote" => self.subir_lote(d),
            otro => Err((
                format!("Este agente no sabe hacer «{otro}». Actualiza shalom-kit."),
                "uso",
            )),
        }
    }

    fn subir_lote(&mut self, d: &Value) -> Respuesta {
        let codigos: Vec<String> = d["codigos"]
            .as_array()
            .map(|c| {
                c.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let pedidos: Vec<Pedido> = self
            .pedidos()
            .map_err(|m| (m, "sin_respuesta"))?
            .into_iter()
            .filter(|p| codigos.contains(&p.codigo))
            .collect();
        if pedidos.is_empty() {
            return Err(("Ninguno de esos pedidos está en la API.".into(), "uso"));
        }
        let con_problemas: Vec<String> = pedidos
            .iter()
            .filter_map(|p| {
                let v = validar::validar_pedido(p);
                (!v.is_empty()).then(|| {
                    format!(
                        "{}: {}",
                        p.codigo,
                        v.iter()
                            .map(|x| x.mensaje.as_str())
                            .collect::<Vec<_>>()
                            .join("; ")
                    )
                })
            })
            .collect();
        if !con_problemas.is_empty() {
            return Err((
                format!(
                    "Corrige estos pedidos antes de subirlos: {}",
                    con_problemas.join(" | ")
                ),
                "uso",
            ));
        }
        let catalogo = self.catalogo().map_err(|m| (m, "sin_respuesta"))?;
        let plantilla = match &self.op.plantilla {
            Some(r) => std::fs::read(r).map_err(|e| {
                (
                    format!("No pude leer la plantilla {}: {e}", r.display()),
                    "uso",
                )
            })?,
            None => {
                self.exigir_pro()?;
                let s = self.pro.as_ref().expect("con sesión");
                self.rt.block_on(s.plantilla()).map_err(de_pro)?
            }
        };
        let origen = Some(texto(d, "origen"))
            .filter(|o| !o.is_empty())
            .or_else(|| self.op.origen.clone());
        let opciones = shalom_excel::OpcionesRelleno {
            origen,
            destino_como_id: false,
        };
        let (xlsx, relleno) =
            shalom_excel::rellenar_plantilla(&plantilla, &pedidos, &catalogo, &opciones)
                .map_err(|m| (m, "uso"))?;
        let pide = d["registrar"].as_bool().unwrap_or(false);
        let registrar = pide && self.op.permitir_registrar;
        self.exigir_pro()?;
        let s = self.pro.as_ref().expect("con sesión");
        let r = self
            .rt
            .block_on(s.subir_lote(&xlsx, registrar))
            .map_err(de_pro)?;
        let mut v = serde_json::to_value(&r).unwrap_or_default();
        v["advertencias"] = json!(relleno.advertencias);
        if pide && !registrar {
            v["nota"] = json!("No se registró: el agente se inició sin --permitir-registrar. Los envíos quedaron en la revisión de Shalom Pro para que una persona los confirme.");
        }
        Ok(v)
    }

    /// Rastrea los pedidos con guía que aún no se entregan y anota los cambios.
    fn vigilar(&mut self) {
        let pedidos = match self.pedidos() {
            Ok(p) => p,
            Err(e) => {
                eprintln!("Vigilancia: {e}");
                return;
            }
        };
        let guias: Vec<(String, String)> = pedidos
            .iter()
            .filter(|p| por_vigilar(p))
            .filter_map(|p| {
                p.guia
                    .as_ref()
                    .map(|g| (g.numero.clone(), g.codigo.clone()))
            })
            .take(shalom_rastreo::MAX_LOTE)
            .collect();
        if guias.is_empty() {
            return;
        }
        let res = self.rt.block_on(shalom_rastreo::rastrear_lote(
            &guias,
            &self.opciones_rastreo(),
        ));
        let cambios = shalom_rastreo::cambios_por_rastreo(&pedidos, &res);
        for (codigo, estado) in &cambios {
            let r = ureq::post(&format!("{}/api/pedidos/{codigo}/estado", self.base))
                .set("Authorization", &self.auth)
                .send_json(json!({ "estado": estado, "detalle": "vigilancia del agente" }));
            match r {
                Ok(_) => println!("Vigilancia: {codigo} → {}", estado.texto()),
                Err(e) => eprintln!("Vigilancia: no pude anotar {codigo}: {e}"),
            }
        }
        println!(
            "Vigilancia: {} guías revisadas, {} cambios.",
            res.len(),
            cambios.len()
        );
    }

    fn pedir_trabajo(&self) -> Result<Option<(String, String, Value)>, String> {
        let ruta = format!(
            "/api/agente/trabajo?version={}&pro={}&registrar={}",
            env!("CARGO_PKG_VERSION"),
            u8::from(self.pro_dentro),
            u8::from(self.op.permitir_registrar)
        );
        let r = self.get(&ruta)?;
        if r.status() == 204 {
            return Ok(None);
        }
        let v: Value = r
            .into_json()
            .map_err(|e| format!("Trabajo ilegible: {e}"))?;
        Ok(Some((
            texto(&v, "id"),
            texto(&v, "tipo"),
            v["datos"].clone(),
        )))
    }

    fn entregar(&self, id: &str, r: &Respuesta) {
        let cuerpo = match r {
            Ok(v) => json!({ "ok": true, "resultado": v }),
            Err((m, c)) => json!({ "ok": false, "error": m, "codigo": c }),
        };
        if let Err(e) = ureq::post(&format!("{}/api/agente/trabajo/{id}", self.base))
            .set("Authorization", &self.auth)
            .timeout(Duration::from_secs(60))
            .send_json(cuerpo)
        {
            eprintln!("No pude entregar el trabajo {id}: {e}");
        }
    }
}

pub fn agente(op: OpcionesAgente) -> Result<ExitCode, String> {
    let base = op.api.trim_end_matches('/').to_string();
    if !base.starts_with("http") {
        return Err(
            "--api debe ser la dirección de tu API, por ejemplo https://shalom.tudominio.com"
                .into(),
        );
    }
    let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let auth = format!("Bearer {}", op.token);
    let mut a = Agente {
        base,
        auth,
        rt,
        pro: None,
        pro_dentro: false,
        op,
    };
    // Primero se revisa que la API conteste y el token sirva.
    a.get("/api/agente")?;
    if a.op.pro {
        a.abrir_pro()?;
    }
    println!(
        "Agente conectado a {}. Esperando trabajos (Ctrl+C para salir).{}",
        a.base,
        if a.op.permitir_registrar {
            " Puede registrar envíos en Shalom Pro."
        } else {
            ""
        }
    );
    let mut ultima_vigilancia: Option<Instant> = None;
    let mut ultima_revision = Instant::now();
    loop {
        if let Some(min) = a.op.vigilar_cada {
            if ultima_vigilancia.is_none_or(|t| t.elapsed() >= Duration::from_secs(min * 60)) {
                a.vigilar();
                ultima_vigilancia = Some(Instant::now());
            }
        }
        if a.pro.is_some() && ultima_revision.elapsed() > Duration::from_secs(60) {
            a.revisar_pro();
            ultima_revision = Instant::now();
        }
        match a.pedir_trabajo() {
            Ok(Some((id, tipo, datos))) => {
                println!("Trabajo {tipo} ({id})…");
                let r = a.hacer(&tipo, &datos);
                match &r {
                    Ok(_) => println!("  listo"),
                    Err((m, _)) => println!("  no se pudo: {m}"),
                }
                a.entregar(&id, &r);
            }
            Ok(None) => std::thread::sleep(Duration::from_secs(2)),
            Err(e) => {
                eprintln!("{e}");
                std::thread::sleep(Duration::from_secs(10));
            }
        }
    }
}
