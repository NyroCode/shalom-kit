//! Reglas de negocio de Shalom en un solo lugar.
//!
//! Todo lo que Shalom puede cambiar vive aquí, para ajustarlo sin tocar la lógica.
//! Los valores por defecto salen de la investigación (ver `docs/investigacion.md`)
//! y de los términos de Shalom citados por terceros: CONFÍRMALOS con los términos
//! vigentes en <https://shalom.com.pe/faq/tyc> antes de prometérselos a un cliente.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reglas {
    /// Horas que el paquete puede esperar en la agencia de destino sin cobro de almacén.
    pub horas_gratis_en_agencia: f64,
    /// Días en agencia tras los que Shalom puede dar el paquete por abandonado.
    pub dias_abandono: f64,
    /// Horas que da Shalom Pro para dejar el paquete en la agencia tras crear la guía.
    pub horas_para_dejar_en_agencia: f64,
    /// Días en destino a partir de los cuales un "Entregado" huele a retorno.
    pub dias_sospecha_retorno: f64,
    /// Máximo de envíos por archivo de carga masiva en Shalom Pro.
    pub max_envios_por_archivo: usize,
    /// Máximo de encomiendas para un mismo destinatario en una carga.
    pub max_encomiendas_por_destinatario: usize,
    /// Minutos para anular una guía mal creada.
    pub minutos_para_anular: u32,
}

impl Default for Reglas {
    fn default() -> Self {
        Self {
            horas_gratis_en_agencia: 48.0,
            dias_abandono: 30.0,
            horas_para_dejar_en_agencia: 24.0,
            dias_sospecha_retorno: 10.0,
            max_envios_por_archivo: 50,
            max_encomiendas_por_destinatario: 10,
            minutos_para_anular: 30,
        }
    }
}
