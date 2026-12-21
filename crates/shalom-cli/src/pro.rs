//! `shalom-kit pro ...`: Shalom Pro desde la terminal, con la sesión que abre una persona.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::Subcommand;
use shalom_rastreo::pro::{EstadoPro, OpcionesPro, SesionPro};

#[derive(Subcommand)]
pub enum AccionPro {
    /// Abre Chrome en Shalom Pro y espera a que una persona entre. La sesión queda guardada
    /// en el perfil de Chrome para los demás comandos.
    Entrar {
        /// Minutos para esperar a que alguien entre.
        #[arg(long, default_value_t = 10)]
        minutos: u64,
    },
    /// Lista los envíos pendientes (orden, código y texto de la fila).
    Pendientes,
    /// Lee la sección «Historial».
    Historial,
    /// Lista los comprobantes y documentos de la cuenta.
    Comprobantes,
    /// Baja el rótulo oficial de una orden pendiente.
    Rotulo {
        orden: String,
        #[arg(long, default_value = "rotulo-shalom.pdf")]
        salida: PathBuf,
    },
    /// Baja la plantilla oficial de carga masiva.
    Plantilla {
        #[arg(long, default_value = "plantilla-shalom.xlsx")]
        salida: PathBuf,
    },
    /// Sube un archivo de carga masiva y muestra la revisión con precios. Con --registrar,
    /// además pulsa «Registrar envíos» (cuesta dinero).
    Subir {
        archivo: PathBuf,
        #[arg(long)]
        registrar: bool,
    },
    /// Cambia la clave de recojo de una orden pendiente.
    Clave { orden: String, clave: String },
    /// Muestra los menús, botones y campos de una pantalla (para ajustar shalom-kit).
    Explorar {
        /// Ruta de la pantalla, por ejemplo /registromasivo. Sin esto, la de inicio.
        ruta: Option<String>,
    },
}

pub fn pro_cmd(
    accion: &AccionPro,
    perfil: Option<PathBuf>,
    diagnostico: Option<PathBuf>,
) -> Result<ExitCode, String> {
    let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let mut op = OpcionesPro::default();
    if let Some(p) = perfil {
        op.navegador.perfil = Some(p);
    }
    rt.block_on(async {
        let s = SesionPro::abrir(&op).await.map_err(|e| e.mensaje)?;
        let r = hacer(&s, accion).await;
        if let (Err(_), Some(c)) = (&r, &diagnostico) {
            if let Ok(ruta) = s.diagnostico(c).await {
                eprintln!("Guardé la página en {} para revisarla.", ruta.display());
            }
        }
        s.cerrar().await;
        r
    })
}

async fn hacer(s: &SesionPro, accion: &AccionPro) -> Result<ExitCode, String> {
    let entrar = |minutos: u64| async move {
        if s.estado().await.map_err(|e| e.mensaje)? != EstadoPro::Dentro {
            println!(
                "Entra a Shalom Pro en la ventana de Chrome con tu correo y tu contraseña.\n\
                 shalom-kit no ve ni guarda la contraseña: usa la sesión que queda abierta."
            );
        }
        s.esperar_ingreso(Duration::from_secs(minutos * 60))
            .await
            .map_err(|e| e.mensaje)
    };
    match accion {
        AccionPro::Entrar { minutos } => {
            entrar(*minutos).await?;
            println!("Listo: la sesión quedó abierta. Ya puedes usar los demás comandos de `shalom-kit pro`.");
        }
        AccionPro::Pendientes => {
            entrar(10).await?;
            let filas = s.pendientes().await.map_err(|e| e.mensaje)?;
            if filas.is_empty() {
                println!("No hay envíos pendientes.");
            }
            for f in filas {
                println!("{} {}  {}", f.orden, f.codigo, f.texto);
            }
        }
        AccionPro::Historial => {
            entrar(10).await?;
            for f in s.historial().await.map_err(|e| e.mensaje)? {
                println!("{}", f.texto);
            }
        }
        AccionPro::Comprobantes => {
            entrar(10).await?;
            for d in s.comprobantes().await.map_err(|e| e.mensaje)? {
                println!("{}  {}", d.texto, d.enlace);
            }
        }
        AccionPro::Rotulo { orden, salida } => {
            entrar(10).await?;
            let pdf = s.rotulo(orden).await.map_err(|e| e.mensaje)?;
            std::fs::write(salida, pdf).map_err(|e| e.to_string())?;
            println!("Rótulo oficial guardado en {}", salida.display());
        }
        AccionPro::Plantilla { salida } => {
            entrar(10).await?;
            let x = s.plantilla().await.map_err(|e| e.mensaje)?;
            std::fs::write(salida, x).map_err(|e| e.to_string())?;
            println!("Plantilla guardada en {}", salida.display());
        }
        AccionPro::Subir { archivo, registrar } => {
            let bytes = std::fs::read(archivo)
                .map_err(|e| format!("No pude leer \"{}\": {e}", archivo.display()))?;
            entrar(10).await?;
            let r = s
                .subir_lote(&bytes, *registrar)
                .await
                .map_err(|e| e.mensaje)?;
            for e in &r.envios {
                println!("{}", e.texto);
            }
            if let Some(t) = r.total {
                println!("Total según Shalom: S/ {t:.2}");
            }
            if r.registrado {
                for o in &r.ordenes {
                    println!("Registrado: orden {} código {}", o.orden, o.codigo);
                }
            } else {
                println!("Los envíos quedaron en la revisión de Shalom Pro. Confírmalos en la ventana o vuelve a correr con --registrar.");
            }
        }
        AccionPro::Clave { orden, clave } => {
            entrar(10).await?;
            s.cambiar_clave(orden, clave).await.map_err(|e| e.mensaje)?;
            println!("Clave de la orden {orden} cambiada.");
        }
        AccionPro::Explorar { ruta } => {
            entrar(10).await?;
            let v = s.explorar(ruta.as_deref()).await.map_err(|e| e.mensaje)?;
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        }
    }
    Ok(ExitCode::SUCCESS)
}
