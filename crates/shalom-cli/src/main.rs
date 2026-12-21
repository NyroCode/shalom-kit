//! Herramienta de terminal de shalom-kit.
//!
//! Cada comando es una función corta que usa el núcleo. Para agregar uno:
//! agrega una variante a `Comando`, su función, y una línea en el README.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};

mod agente;
mod pro;
use shalom_core::{
    agencias, cobros, csv, lotes, mensajes, plazos, rotulo, tarifas, validar, Agencia, Pedido,
    Reglas, TipoPaquete,
};

#[derive(Parser)]
#[command(
    name = "shalom-kit",
    version,
    about = "Herramientas libres para tiendas que envían por Shalom (Perú)"
)]
struct Cli {
    /// Catálogo de agencias (JSON o CSV). Mira docs/agencias.md.
    #[arg(long, global = true, default_value = "datos/agencias.json")]
    agencias: PathBuf,
    #[command(subcommand)]
    comando: Comando,
}

#[derive(Subcommand)]
enum Comando {
    /// Revisa los pedidos y dice qué falta en cada uno.
    Validar { pedidos: PathBuf },
    /// Arma los Excel de carga masiva (máximo 50 por archivo) con la plantilla oficial.
    Lote {
        pedidos: PathBuf,
        /// La plantilla que descargas de Shalom Pro (Registro masivo).
        #[arg(long)]
        plantilla: PathBuf,
        /// Agencia de origen, escrita igual que en la plantilla.
        #[arg(long)]
        origen: Option<String>,
        #[arg(long, default_value = "salida")]
        salida: PathBuf,
    },
    /// Busca la agencia por lo que escribió el cliente, o la más cercana con --cerca lat,lng.
    Agencia {
        texto: Vec<String>,
        #[arg(long, value_parser = leer_coordenadas, allow_hyphen_values = true)]
        cerca: Option<(f64, f64)>,
    },
    /// Texto y enlace de WhatsApp para un pedido.
    Mensaje {
        pedidos: PathBuf,
        codigo: String,
        /// guia_creada, en_transito, en_destino, en_destino_con_saldo, recordatorio_almacen, entregado.
        tipo: Option<String>,
    },
    /// Cruza yapeos o transferencias con los saldos pendientes.
    Conciliar {
        pedidos: PathBuf,
        movimientos: PathBuf,
    },
    /// Lo que hay que hacer hoy con los pedidos de una copia del asistente web (JSON).
    Alertas { copia: PathBuf },
    /// Estado de una guía en la página pública de Shalom (necesita Chrome; no resuelve captchas).
    Rastrear {
        numero: String,
        codigo: String,
        /// Abrir Chrome con ventana para ver qué pasa.
        #[arg(long)]
        con_ventana: bool,
    },
    /// Rastrea hasta 50 guías de un CSV (columnas numero y codigo). Con --api, anota los
    /// cambios de estado en tu API (que avisa a tu webhook). Para si Shalom pide captcha.
    RastrearLote {
        guias: PathBuf,
        /// Tu API de shalom-kit, por ejemplo https://shalom.tudominio.com (o variable SHALOM_API).
        #[arg(long, env = "SHALOM_API")]
        api: Option<String>,
        /// Token de tu API (o variable SHALOM_TOKEN).
        #[arg(long, env = "SHALOM_TOKEN", hide_env_values = true)]
        token: Option<String>,
        #[arg(long)]
        con_ventana: bool,
    },
    /// Rótulo en PDF de un pedido (sin la clave de recojo). Escribe el PDF en --salida.
    Rotulo {
        pedidos: PathBuf,
        codigo: String,
        #[arg(long, default_value = "rotulo.pdf")]
        salida: PathBuf,
        /// Agencia desde donde envías.
        #[arg(long)]
        origen: Option<String>,
    },
    /// Precio de referencia según tu tabla de tarifas (no es el precio de Shalom).
    Cotizar {
        /// SOBRE, "PAQUETE S", "PAQUETE M"...
        paquete: String,
        /// Id de la agencia de origen.
        origen: String,
        /// Id de la agencia de destino.
        destino: String,
        #[arg(long, default_value = "datos/tarifas.json")]
        tarifas: PathBuf,
    },
    /// Agencias por lugar. Sin argumentos lista los departamentos, provincias y distritos.
    Lugar {
        departamento: Option<String>,
        provincia: Option<String>,
        distrito: Option<String>,
    },
    /// Sugiere una clave de recojo válida para un documento.
    Clave { documento: String },
    /// Tarifa real de Shalom para una ruta, leída de su calculadora pública (necesita Chrome).
    CotizarShalom {
        /// Agencia, distrito o ciudad de origen, como la escribirías en la web de Shalom.
        origen: String,
        destino: String,
        /// Servicio aéreo en vez de terrestre.
        #[arg(long)]
        aereo: bool,
        #[arg(long)]
        con_ventana: bool,
    },
    /// Catálogo oficial de agencias, leído de la página pública de Shalom (necesita Chrome).
    AgenciasOficiales {
        /// Solo estos departamentos (se puede repetir). Sin esto, los 25.
        #[arg(long = "departamento")]
        departamentos: Vec<String>,
        /// Dónde guardar el catálogo (JSON). Sin esto, lo muestra.
        #[arg(long)]
        salida: Option<PathBuf>,
        #[arg(long)]
        con_ventana: bool,
    },
    /// Shalom Pro con la sesión que abre una persona en la ventana (no guarda contraseñas).
    Pro {
        #[command(subcommand)]
        accion: pro::AccionPro,
        /// Carpeta del perfil de Chrome donde queda la sesión (por defecto ~/.shalom-kit/perfil-pro).
        #[arg(long, global = true)]
        perfil: Option<PathBuf>,
        /// Si algo falla, guarda la página aquí (HTML y captura) para ajustar shalom-kit.
        #[arg(long, global = true)]
        diagnostico: Option<PathBuf>,
    },
    /// Hace en esta PC, con Chrome, lo que piden tu API o Claude (ver docs/agente.md).
    Agente {
        /// Tu API de shalom-kit, por ejemplo https://shalom.tudominio.com (o variable SHALOM_API).
        #[arg(long, env = "SHALOM_API")]
        api: String,
        /// Token de tu API (o variable SHALOM_TOKEN).
        #[arg(long, env = "SHALOM_TOKEN", hide_env_values = true)]
        token: String,
        /// Abrir Shalom Pro en una ventana para que una persona entre y atender sus trabajos.
        #[arg(long)]
        pro: bool,
        /// Permitir que el agente pulse «Registrar envíos» (cuesta dinero) cuando se lo pidan.
        #[arg(long)]
        permitir_registrar: bool,
        /// Rastrear cada N minutos los pedidos con guía y anotar los cambios (avisa al webhook).
        #[arg(long, value_name = "MINUTOS")]
        vigilar_cada: Option<u64>,
        /// Plantilla de carga masiva ya descargada. Sin esto, se baja de Shalom Pro.
        #[arg(long)]
        plantilla: Option<PathBuf>,
        /// Agencia de origen, escrita igual que en la plantilla.
        #[arg(long)]
        origen: Option<String>,
        /// Ver las ventanas de Chrome de los trabajos públicos.
        #[arg(long)]
        con_ventana: bool,
        #[arg(long)]
        perfil: Option<PathBuf>,
    },
}

fn leer_coordenadas(s: &str) -> Result<(f64, f64), String> {
    let (a, b) = s
        .split_once(',')
        .ok_or("Usa lat,lng, por ejemplo -16.39,-71.54")?;
    Ok((
        a.trim().parse().map_err(|_| "Latitud inválida")?,
        b.trim().parse().map_err(|_| "Longitud inválida")?,
    ))
}

fn ahora() -> String {
    chrono::Local::now()
        .fixed_offset()
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

fn cargar_agencias(ruta: &Path) -> Result<Vec<Agencia>, String> {
    let texto = fs::read_to_string(ruta).map_err(|_| format!("No pude leer el catálogo de agencias en \"{}\". Usa --agencias o mira docs/agencias.md.", ruta.display()))?;
    agencias::catalogo_desde_texto(&texto)
}

fn cargar_pedidos(ruta: &Path, catalogo: &[Agencia]) -> Result<Vec<Pedido>, String> {
    let bytes = fs::read(ruta).map_err(|e| format!("No pude leer \"{}\": {e}", ruta.display()))?;
    let hoja = shalom_excel::leer_hoja(&bytes, &ruta.to_string_lossy())?;
    for a in &hoja.avisos {
        eprintln!("aviso: {a}");
    }
    let imp = csv::pedidos_desde_filas(&hoja.filas, &ahora());
    for e in &imp.errores {
        eprintln!("fila {}: {}", e.fila, e.mensaje);
    }
    // Si la hoja trae el nombre de la agencia y calza con una sola, se usa.
    Ok(imp
        .pedidos
        .into_iter()
        .map(|mut p| {
            if p.agencia_destino_id.is_none() {
                if let Some(t) = &p.agencia_destino_texto {
                    let s = agencias::buscar_agencias(catalogo, t, 2);
                    if let Some(x) = s.first().filter(|x| {
                        x.puntaje >= 1.0 && s.get(1).is_none_or(|y| y.puntaje < x.puntaje)
                    }) {
                        p.agencia_destino_id = Some(x.agencia.id.clone());
                    }
                }
            }
            p
        })
        .collect())
}

fn validar_cmd(cli: &Cli, ruta: &Path) -> Result<ExitCode, String> {
    let catalogo = cargar_agencias(&cli.agencias).unwrap_or_default();
    let pedidos = cargar_pedidos(ruta, &catalogo)?;
    let mut malos = 0;
    let revision = validar::revisar_pedidos(&pedidos, &catalogo);
    let sin_problemas = Vec::new();
    for p in &pedidos {
        let problemas = revision.get(&p.codigo).unwrap_or(&sin_problemas);
        if problemas.is_empty() {
            println!("✓ {}", p.codigo);
            continue;
        }
        malos += 1;
        println!("✗ {}", p.codigo);
        for pr in problemas {
            println!("    - {}", pr.mensaje);
        }
        if let (None, Some(t)) = (&p.agencia_destino_id, &p.agencia_destino_texto) {
            let s = agencias::buscar_agencias(&catalogo, t, 3);
            if !s.is_empty() {
                println!(
                    "    agencia sugerida para \"{t}\": {}",
                    s.iter()
                        .map(|c| format!("{} [{}]", c.agencia.nombre, c.agencia.id))
                        .collect::<Vec<_>>()
                        .join(" · ")
                );
            }
        }
        if problemas.iter().any(|x| x.campo == "clave") {
            println!(
                "    clave sugerida: {}",
                validar::sugerir_clave(&p.destinatario.documento)
            );
        }
    }
    println!("\n{} listos, {malos} con problemas.", pedidos.len() - malos);
    Ok(if malos > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

fn lote_cmd(
    cli: &Cli,
    ruta: &Path,
    plantilla: &Path,
    origen: Option<String>,
    salida: &Path,
) -> Result<ExitCode, String> {
    let catalogo = cargar_agencias(&cli.agencias)?;
    let pedidos = cargar_pedidos(ruta, &catalogo)?;
    let bytes_plantilla = fs::read(plantilla).map_err(|_| {
        "Falta la plantilla: descárgala de tu Shalom Pro (Registro masivo).".to_string()
    })?;
    let lote = lotes::armar_lote(&pedidos, &Reglas::default());
    fs::create_dir_all(salida).map_err(|e| e.to_string())?;
    let opciones = shalom_excel::OpcionesRelleno {
        origen,
        destino_como_id: false,
    };
    for (i, archivo) in lote
        .archivos
        .iter()
        .enumerate()
        .filter(|(_, a)| !a.is_empty())
    {
        let (bytes, r) =
            shalom_excel::rellenar_plantilla(&bytes_plantilla, archivo, &catalogo, &opciones)?;
        let destino = salida.join(format!("carga-masiva-{}.xlsx", i + 1));
        fs::write(&destino, bytes).map_err(|e| e.to_string())?;
        println!(
            "{}: {} envíos ({})",
            destino.display(),
            r.filas,
            archivo
                .iter()
                .map(|p| p.codigo.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        for a in r.advertencias {
            println!("  ! {a}");
        }
    }
    for a in &lote.apartados {
        println!(
            "apartado {}: {}",
            a.pedido.codigo,
            a.problemas
                .iter()
                .map(|x| x.mensaje.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
    for d in &lote.duplicados {
        println!("revisar {}: {}", d.codigos.join(" y "), d.motivo);
    }
    println!("\nSube cada archivo en Shalom Pro y revisa el precio en la pantalla de revisión antes de \"Registrar envíos\".");
    Ok(ExitCode::SUCCESS)
}

fn run(cli: &Cli) -> Result<ExitCode, String> {
    match &cli.comando {
        Comando::Validar { pedidos } => validar_cmd(cli, pedidos),
        Comando::Lote {
            pedidos,
            plantilla,
            origen,
            salida,
        } => lote_cmd(cli, pedidos, plantilla, origen.clone(), salida),
        Comando::Agencia { texto, cerca } => {
            let catalogo = cargar_agencias(&cli.agencias)?;
            if let Some((lat, lng)) = cerca {
                for c in agencias::agencias_cercanas(&catalogo, *lat, *lng, 5) {
                    println!("{} km  {} [{}]", c.km, c.agencia.nombre, c.agencia.id);
                }
            } else {
                let r = agencias::buscar_agencias(&catalogo, &texto.join(" "), 5);
                if r.is_empty() {
                    println!("Ninguna agencia coincide. Prueba con el distrito o la provincia.");
                }
                for c in r {
                    println!(
                        "{:.2}  {} — {}, {} [{}]",
                        c.puntaje,
                        c.agencia.nombre,
                        c.agencia.distrito,
                        c.agencia.provincia,
                        c.agencia.id
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Comando::Mensaje {
            pedidos,
            codigo,
            tipo,
        } => {
            let catalogo = cargar_agencias(&cli.agencias).unwrap_or_default();
            let ps = cargar_pedidos(pedidos, &catalogo)?;
            let p = ps
                .iter()
                .find(|p| &p.codigo == codigo)
                .ok_or(format!("No encontré el pedido {codigo}."))?;
            let tipo = match tipo {
                Some(t) => {
                    mensajes::TipoMensaje::desde_texto(t).ok_or("Tipo de mensaje desconocido.")?
                }
                None => {
                    mensajes::mensaje_para_estado(p).unwrap_or(mensajes::TipoMensaje::EnDestino)
                }
            };
            let agencia = p
                .agencia_destino_id
                .as_deref()
                .and_then(|id| catalogo.iter().find(|a| a.id == id));
            let m = mensajes::armar_mensaje(p, tipo, agencia, &Reglas::default(), None);
            println!("{}", m.texto);
            if !m.faltan.is_empty() {
                println!(
                    "\n! Faltan datos: {}. No lo mandes así.",
                    m.faltan.join(", ")
                );
            }
            println!("\n{}", m.enlace);
            Ok(ExitCode::SUCCESS)
        }
        Comando::Conciliar {
            pedidos,
            movimientos,
        } => {
            let ps = cargar_pedidos(pedidos, &[])?;
            let bytes = fs::read(movimientos).map_err(|e| e.to_string())?;
            let hoja = shalom_excel::leer_hoja(&bytes, &movimientos.to_string_lossy())?;
            let movs: Vec<cobros::Movimiento> = hoja
                .filas
                .iter()
                .enumerate()
                .map(|(i, f)| cobros::Movimiento {
                    id: f
                        .get("id")
                        .cloned()
                        .unwrap_or_else(|| format!("M{}", i + 1)),
                    monto: csv::numero(f.get("monto").map(String::as_str).unwrap_or("")),
                    fecha: f.get("fecha").cloned().unwrap_or_default(),
                    de: f.get("de").cloned(),
                    nota: f.get("nota").cloned(),
                })
                .collect();
            let r = cobros::conciliar(&ps, &movs);
            for c in &r.cruzados {
                let motivo = if c.motivo == cobros::MotivoCruce::CodigoEnNota {
                    "código en la nota"
                } else {
                    "único saldo con ese monto"
                };
                println!(
                    "✓ {} → {} (S/ {:.2}, {motivo})",
                    c.movimiento_id, c.codigo, c.monto
                );
            }
            for d in &r.dudosos {
                println!(
                    "? {} puede ser de: {}",
                    d.movimiento_id,
                    d.codigos.join(", ")
                );
            }
            for m in &r.sin_pedido {
                println!("· {m} no calza con ningún saldo");
            }
            if !r.pedidos_sin_pago.is_empty() {
                println!("Siguen con saldo: {}", r.pedidos_sin_pago.join(", "));
            }
            Ok(ExitCode::SUCCESS)
        }
        Comando::Alertas { copia } => {
            let texto = fs::read_to_string(copia).map_err(|e| e.to_string())?;
            let v: serde_json::Value = serde_json::from_str(&texto)
                .map_err(|e| format!("La copia no es un JSON válido: {e}"))?;
            let ps: Vec<Pedido> =
                serde_json::from_value(v.get("pedidos").cloned().unwrap_or_default())
                    .map_err(|e| e.to_string())?;
            let hoy = plazos::parsear_fecha(&ahora()).ok_or("Reloj inválido")?;
            let a = plazos::alertas_del_dia(&ps, hoy, &Reglas::default());
            if a.is_empty() {
                println!("Nada pendiente por hoy.");
            }
            for x in a {
                println!("[{:?}] {} · {}", x.urgencia, x.codigo, x.mensaje);
            }
            Ok(ExitCode::SUCCESS)
        }
        Comando::Rastrear {
            numero,
            codigo,
            con_ventana,
        } => {
            let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
            let op = shalom_rastreo::Opciones {
                con_ventana: *con_ventana,
                ..Default::default()
            };
            let r = rt.block_on(shalom_rastreo::rastrear(numero, codigo, &op));
            println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
            Ok(match r.error {
                None => ExitCode::SUCCESS,
                Some(shalom_rastreo::ErrorRastreo::NoEncontrada) => ExitCode::from(3),
                Some(shalom_rastreo::ErrorRastreo::Uso) => ExitCode::from(2),
                Some(_) => ExitCode::from(4),
            })
        }
        Comando::RastrearLote {
            guias,
            api,
            token,
            con_ventana,
        } => rastrear_lote_cmd(guias, api.as_deref(), token.as_deref(), *con_ventana),
        Comando::Rotulo {
            pedidos,
            codigo,
            salida,
            origen,
        } => {
            let catalogo = cargar_agencias(&cli.agencias).unwrap_or_default();
            let ps = cargar_pedidos(pedidos, &catalogo)?;
            let p = ps
                .iter()
                .find(|p| &p.codigo == codigo)
                .ok_or(format!("No encontré el pedido {codigo}."))?;
            let agencia = p
                .agencia_destino_id
                .as_deref()
                .and_then(|id| catalogo.iter().find(|a| a.id == id));
            fs::write(salida, rotulo::rotulo_pdf(p, agencia, origen.as_deref()))
                .map_err(|e| format!("No pude escribir \"{}\": {e}", salida.display()))?;
            println!("Rótulo guardado en {}", salida.display());
            Ok(ExitCode::SUCCESS)
        }
        Comando::Cotizar {
            paquete,
            origen,
            destino,
            tarifas,
        } => {
            let catalogo = cargar_agencias(&cli.agencias)?;
            let texto = fs::read_to_string(tarifas).map_err(|_| {
                format!(
                    "No pude leer \"{}\". Copia datos/tarifas.ejemplo.json y pon tus precios.",
                    tarifas.display()
                )
            })?;
            let tabla: tarifas::TablaTarifas = serde_json::from_str(&texto)
                .map_err(|e| format!("Tabla de tarifas inválida: {e}"))?;
            let paq = TipoPaquete::desde_texto(paquete)
                .ok_or(format!("Paquete \"{paquete}\" desconocido."))?;
            let buscar = |id: &str| {
                catalogo
                    .iter()
                    .find(|a| a.id == id)
                    .ok_or(format!("No encontré la agencia {id} en el catálogo."))
            };
            let c = tarifas::cotizar(&tabla, paq, buscar(origen)?, buscar(destino)?);
            match c.precio {
                Some(p) => println!("S/ {p:.2} ({:?})", c.zona),
                None => println!("Sin precio ({:?})", c.zona),
            }
            println!("{}", c.nota);
            Ok(ExitCode::SUCCESS)
        }
        Comando::Lugar {
            departamento,
            provincia,
            distrito,
        } => {
            let catalogo = cargar_agencias(&cli.agencias)?;
            if departamento.is_none() {
                for (d, provs) in agencias::ubigeo(&catalogo) {
                    println!("{d}");
                    for (p, dists) in provs {
                        println!("  {p}: {}", dists.join(", "));
                    }
                }
            } else {
                let v = agencias::agencias_en(
                    &catalogo,
                    departamento.as_deref().unwrap_or(""),
                    provincia.as_deref().unwrap_or(""),
                    distrito.as_deref().unwrap_or(""),
                );
                if v.is_empty() {
                    println!("No hay agencias que reciban envíos en ese lugar.");
                }
                for a in v {
                    println!("{} — {} [{}]", a.nombre, a.distrito, a.id);
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Comando::Clave { documento } => {
            println!("{}", validar::sugerir_clave(documento));
            Ok(ExitCode::SUCCESS)
        }
        Comando::CotizarShalom {
            origen,
            destino,
            aereo,
            con_ventana,
        } => {
            let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
            let mut op = shalom_rastreo::tarifa_real::OpcionesTarifa::default();
            op.navegador.con_ventana = *con_ventana;
            let c = rt.block_on(shalom_rastreo::tarifa_real::cotizar_en_shalom(
                origen, destino, *aereo, &op,
            ))?;
            println!(
                "{} → {} ({}{})",
                c.origen_elegido,
                c.destino_elegido,
                c.servicio,
                c.tiempo
                    .as_deref()
                    .map(|t| format!(", llega en {t}"))
                    .unwrap_or_default()
            );
            for p in &c.precios {
                println!(
                    "  {:<12} S/ {:>7.2}{}",
                    p.paquete,
                    p.precio,
                    p.medidas
                        .as_deref()
                        .map(|m| format!("  ({m})"))
                        .unwrap_or_default()
                );
            }
            println!(
                "Precios de la calculadora pública de Shalom, consultados el {}.",
                c.consultado_en
            );
            Ok(ExitCode::SUCCESS)
        }
        Comando::AgenciasOficiales {
            departamentos,
            salida,
            con_ventana,
        } => {
            let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
            let mut op = shalom_rastreo::agencias_oficiales::OpcionesAgencias {
                departamentos: departamentos.clone(),
                ..Default::default()
            };
            op.navegador.con_ventana = *con_ventana;
            let c = rt.block_on(shalom_rastreo::agencias_oficiales::agencias_oficiales(&op))?;
            let json = serde_json::to_string_pretty(&c.agencias).map_err(|e| e.to_string())?;
            match salida {
                Some(r) => {
                    fs::write(r, json)
                        .map_err(|e| format!("No pude escribir \"{}\": {e}", r.display()))?;
                    println!(
                        "{} agencias guardadas en {} ({} sin distrito reconocido).",
                        c.total,
                        r.display(),
                        c.sin_distrito
                    );
                }
                None => println!("{json}"),
            }
            Ok(ExitCode::SUCCESS)
        }
        Comando::Pro {
            accion,
            perfil,
            diagnostico,
        } => pro::pro_cmd(accion, perfil.clone(), diagnostico.clone()),
        Comando::Agente {
            api,
            token,
            pro,
            permitir_registrar,
            vigilar_cada,
            plantilla,
            origen,
            con_ventana,
            perfil,
        } => agente::agente(agente::OpcionesAgente {
            api: api.clone(),
            token: token.clone(),
            pro: *pro,
            permitir_registrar: *permitir_registrar,
            vigilar_cada: *vigilar_cada,
            plantilla: plantilla.clone(),
            origen: origen.clone(),
            con_ventana: *con_ventana,
            perfil: perfil.clone(),
        }),
    }
}

fn rastrear_lote_cmd(
    ruta: &Path,
    api: Option<&str>,
    token: Option<&str>,
    con_ventana: bool,
) -> Result<ExitCode, String> {
    let texto = fs::read_to_string(ruta)
        .map_err(|e| format!("No pude leer \"{}\": {e}", ruta.display()))?;
    let guias = shalom_rastreo::guias_desde_csv(&texto)?;
    let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let op = shalom_rastreo::Opciones {
        con_ventana,
        ..Default::default()
    };
    let res = rt.block_on(shalom_rastreo::rastrear_lote(&guias, &op));
    let mut bloqueado = false;
    for (n, c, r) in &res {
        let estado = r
            .estado_shalom
            .clone()
            .or_else(|| r.error.map(|e| format!("{e:?}")))
            .unwrap_or_default();
        println!("{n} {c}: {estado}");
        bloqueado |= r.error == Some(shalom_rastreo::ErrorRastreo::Bloqueado);
    }
    if bloqueado {
        eprintln!("Shalom pidió captcha o login: se paró ahí. Vuelve a intentar más tarde.");
    }
    if let Some(api) = api {
        let token = token.ok_or("Falta --token (o la variable SHALOM_TOKEN) para usar --api.")?;
        let base = api.trim_end_matches('/');
        let auth = format!("Bearer {token}");
        let pedidos: Vec<Pedido> = ureq::get(&format!("{base}/api/pedidos"))
            .set("Authorization", &auth)
            .call()
            .map_err(|e| format!("No pude leer los pedidos de la API: {e}"))?
            .into_json()
            .map_err(|e| format!("La API no devolvió pedidos: {e}"))?;
        let cambios = shalom_rastreo::cambios_por_rastreo(&pedidos, &res);
        for (codigo, estado) in &cambios {
            ureq::post(&format!("{base}/api/pedidos/{codigo}/estado"))
                .set("Authorization", &auth)
                .send_json(serde_json::json!({ "estado": estado, "detalle": "rastreo en lote" }))
                .map_err(|e| format!("No pude anotar {codigo}: {e}"))?;
            println!("anotado: {codigo} → {}", estado.texto());
        }
        println!("{} cambios anotados en la API.", cambios.len());
    }
    Ok(if bloqueado {
        ExitCode::from(4)
    } else {
        ExitCode::SUCCESS
    })
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(&cli) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error: {e}");
            ExitCode::from(2)
        }
    }
}
