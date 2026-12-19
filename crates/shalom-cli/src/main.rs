//! Herramienta de terminal de shalom-kit.
//!
//! Cada comando es una función corta que usa el núcleo. Para agregar uno:
//! agrega una variante a `Comando`, su función, y una línea en el README.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use shalom_core::{
    agencias, cobros, csv, lotes, mensajes, plazos, validar, Agencia, Pedido, Reglas,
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
    /// Sugiere una clave de recojo válida para un documento.
    Clave { documento: String },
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
        Comando::Clave { documento } => {
            println!("{}", validar::sugerir_clave(documento));
            Ok(ExitCode::SUCCESS)
        }
    }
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
