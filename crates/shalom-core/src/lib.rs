//! # shalom-core
//!
//! Núcleo de shalom-kit: reglas y lógica pura para tiendas que envían por Shalom (Perú).
//! Sin red, sin disco y sin reloj escondido: la hora se pasa como parámetro.
//! Corre igual en la terminal, en Cloudflare Workers y en el navegador (WebAssembly).
//!
//! Mapa rápido (ver `AGENTS.md` en la raíz para más):
//! - [`config`]: plazos y límites de Shalom (lo único que hay que tocar si Shalom los cambia).
//! - [`validar`]: DNI, RUC, celular, clave de recojo, pedido completo.
//! - [`agencias`]: buscar agencia por texto o por cercanía; leer catálogos.
//! - [`lotes`]: partir la carga masiva, apartar incompletos, señalar duplicados.
//! - [`plazos`]: ciclo de vida y alertas del día.
//! - [`mensajes`]: textos y enlaces de WhatsApp.
//! - [`cobros`]: cruzar pagos con saldos.
//! - [`csv`]: leer hojas de pedidos.
//! - [`webhooks`]: avisos firmados cuando cambia el estado de un pedido.
//! - [`rotulo`]: rótulo propio en PDF (sin la clave de recojo).
//! - [`tarifas`]: precios de referencia desde una tabla que llena la tienda.
//! - [`dni`]: leer la respuesta de un servicio de DNI con token propio.

pub mod agencias;
pub mod cobros;
pub mod config;
pub mod csv;
pub mod dni;
pub mod lotes;
pub mod mensajes;
pub mod plazos;
pub mod rotulo;
pub mod tarifas;
pub mod tipos;
pub mod ubigeo;
pub mod validar;
pub mod webhooks;

pub use config::Reglas;
pub use tipos::*;

#[cfg(test)]
pub(crate) mod prueba {
    //! Datos de prueba compartidos. Los DNI y celulares son inventados.
    use crate::tipos::*;

    /// Pedido válido de base; cada prueba cambia solo lo que le importa.
    pub fn pedido(codigo: &str) -> Pedido {
        Pedido {
            codigo: codigo.into(),
            destinatario: Destinatario {
                tipo_documento: TipoDocumento::Dni,
                documento: "45678912".into(),
                nombre: Some("Rosa Quispe".into()),
                celular: "987654321".into(),
            },
            agencia_destino_id: Some("EJ-001".into()),
            agencia_destino_texto: None,
            paquete: TipoPaquete::S,
            declaracion: Declaracion::Ropa,
            clave: Some("9812".into()),
            total: 100.0,
            metodo_cobro: MetodoCobro::Pagado,
            pagos: vec![Pago {
                monto: 100.0,
                fecha: "2026-12-01T10:00:00-05:00".into(),
                medio: MedioPago::Yape,
                referencia: None,
            }],
            guia: None,
            estado: EstadoEnvio::Listo,
            eventos: vec![],
            creado_en: "2026-12-01T10:00:00-05:00".into(),
            detalle: None,
        }
    }

    pub fn catalogo() -> Vec<Agencia> {
        crate::agencias::catalogo_desde_texto(include_str!("../../../datos/agencias.ejemplo.json"))
            .unwrap()
    }
}
