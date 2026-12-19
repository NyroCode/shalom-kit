//! Tipos del dominio.
//!
//! Si agregas un campo a [`Pedido`], agrégalo también en `csv.rs` (lectura),
//! en `crates/shalom-worker/schema.sql` si quieres filtrar por él, y en las pruebas.
//! Los nombres en JSON son los mismos que en Rust (snake_case), así la web y la
//! API hablan el mismo idioma.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "UPPERCASE")]
pub enum TipoDocumento {
    #[default]
    Dni,
    Ce,
    Ruc,
}

impl TipoDocumento {
    pub fn texto(self) -> &'static str {
        match self {
            Self::Dni => "DNI",
            Self::Ce => "CE",
            Self::Ruc => "RUC",
        }
    }

    pub fn desde_texto(t: &str) -> Option<Self> {
        match t.trim().to_uppercase().as_str() {
            "DNI" | "" => Some(Self::Dni),
            "CE" | "CARNET DE EXTRANJERIA" | "CARNÉ DE EXTRANJERÍA" => Some(Self::Ce),
            "RUC" => Some(Self::Ruc),
            _ => None,
        }
    }
}

/// Tipos de paquete de la carga masiva de Shalom Pro (columna MERCADERIA).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TipoPaquete {
    #[serde(rename = "SOBRE")]
    Sobre,
    #[serde(rename = "PAQUETE XXS")]
    Xxs,
    #[serde(rename = "PAQUETE XS")]
    Xs,
    #[serde(rename = "PAQUETE S")]
    S,
    #[serde(rename = "PAQUETE M")]
    M,
    #[serde(rename = "PAQUETE L")]
    L,
    #[default]
    #[serde(rename = "OTRO")]
    Otro,
}

impl TipoPaquete {
    pub const TODOS: [TipoPaquete; 7] = [
        Self::Sobre,
        Self::Xxs,
        Self::Xs,
        Self::S,
        Self::M,
        Self::L,
        Self::Otro,
    ];

    /// Texto tal como lo escribe Shalom en la plantilla.
    pub fn texto(self) -> &'static str {
        match self {
            Self::Sobre => "SOBRE",
            Self::Xxs => "PAQUETE XXS",
            Self::Xs => "PAQUETE XS",
            Self::S => "PAQUETE S",
            Self::M => "PAQUETE M",
            Self::L => "PAQUETE L",
            Self::Otro => "OTRO",
        }
    }

    /// Acepta "PAQUETE S", "s", "Paquete s", "sobre"...
    pub fn desde_texto(t: &str) -> Option<Self> {
        let t = t.trim().to_uppercase();
        Self::TODOS
            .into_iter()
            .find(|p| p.texto() == t || p.texto() == format!("PAQUETE {t}"))
    }
}

/// Declaración jurada obligatoria en Shalom Pro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Declaracion {
    #[default]
    #[serde(rename = "Articulos de uso personal")]
    UsoPersonal,
    #[serde(rename = "Documentos")]
    Documentos,
    #[serde(rename = "Ropa")]
    Ropa,
    #[serde(rename = "Electrodomesticos")]
    Electrodomesticos,
}

impl Declaracion {
    pub fn texto(self) -> &'static str {
        match self {
            Self::UsoPersonal => "Articulos de uso personal",
            Self::Documentos => "Documentos",
            Self::Ropa => "Ropa",
            Self::Electrodomesticos => "Electrodomesticos",
        }
    }

    pub fn desde_texto(t: &str) -> Option<Self> {
        let t = crate::agencias::normalizar_texto_simple(t);
        [
            Self::UsoPersonal,
            Self::Documentos,
            Self::Ropa,
            Self::Electrodomesticos,
        ]
        .into_iter()
        .find(|d| {
            crate::agencias::normalizar_texto_simple(d.texto()) == t
                || (t == "uso personal" && *d == Self::UsoPersonal)
        })
    }
}

/// Estados del envío desde el punto de vista de la tienda.
/// Las cuatro etapas públicas de Shalom son `EnOrigen`, `EnTransito`, `EnDestino` y `Entregado`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EstadoEnvio {
    /// Faltan datos.
    #[default]
    Borrador,
    /// Validado, listo para cargar en Shalom Pro.
    Listo,
    /// Ya tiene número de orden y código.
    GuiaCreada,
    EnOrigen,
    EnTransito,
    EnDestino,
    Entregado,
    /// Vuelve a la tienda (no lo recogieron, abandono, rechazo).
    Retorno,
    Anulado,
}

impl EstadoEnvio {
    pub fn texto(self) -> &'static str {
        match self {
            Self::Borrador => "borrador",
            Self::Listo => "listo",
            Self::GuiaCreada => "guia_creada",
            Self::EnOrigen => "en_origen",
            Self::EnTransito => "en_transito",
            Self::EnDestino => "en_destino",
            Self::Entregado => "entregado",
            Self::Retorno => "retorno",
            Self::Anulado => "anulado",
        }
    }

    pub fn desde_texto(t: &str) -> Option<Self> {
        serde_json::from_value(serde_json::Value::String(t.trim().to_string())).ok()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FuenteEvento {
    Manual,
    RastreoPublico,
    Importado,
    Sistema,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evento {
    pub estado: EstadoEnvio,
    /// ISO 8601, con zona (p. ej. `2026-12-19T08:00:00-05:00`).
    pub fecha: String,
    pub fuente: FuenteEvento,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detalle: Option<String>,
}

/// Detalles de eventos que el sistema reconoce.
pub const DETALLE_AVISO_LLEGADA: &str = "aviso_llegada_enviado";
pub const DETALLE_RECOJO_CONFIRMADO: &str = "recojo_confirmado";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Destinatario {
    #[serde(default)]
    pub tipo_documento: TipoDocumento,
    pub documento: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nombre: Option<String>,
    /// Celular peruano de 9 dígitos, sin +51.
    pub celular: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Guia {
    /// Número de orden que imprime Shalom en el ticket.
    pub numero: String,
    /// Código de 4 caracteres del ticket.
    pub codigo: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MetodoCobro {
    #[default]
    Pagado,
    AdelantoYSaldo,
    CobroSeguro,
    ContraentregaTienda,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MedioPago {
    Yape,
    Plin,
    Transferencia,
    Efectivo,
    CobroSeguro,
    #[default]
    Otro,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pago {
    pub monto: f64,
    #[serde(default)]
    pub fecha: String,
    #[serde(default)]
    pub medio: MedioPago,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub referencia: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pedido {
    /// Código corto que la tienda usa con el cliente, p. ej. "A1B2". Es la clave del pedido.
    pub codigo: String,
    pub destinatario: Destinatario,
    /// Id de agencia del catálogo (ver `agencias.rs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agencia_destino_id: Option<String>,
    /// Lo que escribió el cliente, p. ej. "shalom de cerro colorado".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agencia_destino_texto: Option<String>,
    #[serde(default)]
    pub paquete: TipoPaquete,
    #[serde(default)]
    pub declaracion: Declaracion,
    /// Clave de recojo de 4 dígitos que el cliente dirá en la agencia.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clave: Option<String>,
    /// Total del pedido en soles.
    #[serde(default)]
    pub total: f64,
    #[serde(default)]
    pub metodo_cobro: MetodoCobro,
    #[serde(default)]
    pub pagos: Vec<Pago>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guia: Option<Guia>,
    #[serde(default)]
    pub estado: EstadoEnvio,
    #[serde(default)]
    pub eventos: Vec<Evento>,
    #[serde(default)]
    pub creado_en: String,
    /// Detalle de productos para detectar duplicados, p. ej. "polo negro M x2".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detalle: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Agencia {
    pub id: String,
    pub nombre: String,
    #[serde(default)]
    pub departamento: String,
    #[serde(default)]
    pub provincia: String,
    #[serde(default)]
    pub distrito: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direccion: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lat: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lng: Option<f64>,
    /// `Some(false)` si la agencia no recibe envíos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recibe: Option<bool>,
}

/// Resultado de validar algo: nunca falla, siempre explica.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problema {
    pub campo: String,
    pub mensaje: String,
}

impl Problema {
    pub fn nuevo(campo: &str, mensaje: impl Into<String>) -> Self {
        Self {
            campo: campo.to_string(),
            mensaje: mensaje.into(),
        }
    }
}
