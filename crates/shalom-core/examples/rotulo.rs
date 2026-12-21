//! Genera un rótulo de ejemplo: `cargo run -p shalom-core --example rotulo > rotulo.pdf`
use shalom_core::*;
fn main() {
    let cat = agencias::catalogo_desde_texto(include_str!("../../../datos/agencias.ejemplo.json"))
        .unwrap();
    let p = Pedido {
        codigo: "A1B2".into(),
        destinatario: Destinatario {
            tipo_documento: TipoDocumento::Dni,
            documento: "45678912".into(),
            nombre: Some("Rosa Quispe Mamani".into()),
            celular: "987654321".into(),
        },
        agencia_destino_id: Some("EJ-002".into()),
        agencia_destino_texto: None,
        paquete: TipoPaquete::S,
        declaracion: Declaracion::Ropa,
        clave: Some("9812".into()),
        total: 89.9,
        metodo_cobro: MetodoCobro::Pagado,
        pagos: vec![],
        guia: Some(Guia {
            numero: "104167642".into(),
            codigo: "9DPK".into(),
        }),
        estado: EstadoEnvio::GuiaCreada,
        eventos: vec![],
        creado_en: String::new(),
        detalle: Some("polo negro M x2 (algodón)".into()),
    };
    use std::io::Write;
    std::io::stdout()
        .write_all(&rotulo::rotulo_pdf(
            &p,
            cat.iter().find(|a| a.id == "EJ-002"),
            Some("EJEMPLO Arequipa Cayma"),
        ))
        .unwrap();
}
