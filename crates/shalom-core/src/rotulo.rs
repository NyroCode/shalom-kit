//! Rótulo propio en PDF para pegar en el paquete (no es el rótulo oficial de Shalom).
//!
//! PDF mínimo escrito a mano: una hoja A6 con letra Helvetica, sin dependencias.
//! Nunca imprime la clave de recojo: quien ve el paquete no debe poder recogerlo.

use crate::tipos::{Agencia, Pedido};

/// Escapa texto para un string de PDF (WinAnsi: tildes y ñ como octal).
fn texto_pdf(t: &str) -> String {
    let mut out = String::new();
    for c in t.chars() {
        match c {
            '(' | ')' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            c if (c as u32) >= 0xA0 && (c as u32) <= 0xFF => {
                out.push_str(&format!("\\{:03o}", c as u32))
            }
            _ => out.push('?'),
        }
    }
    out
}

/// Corta un texto largo en líneas de a lo más `ancho` caracteres.
fn partir(t: &str, ancho: usize) -> Vec<String> {
    let mut lineas = Vec::new();
    let mut actual = String::new();
    for palabra in t.split_whitespace() {
        if !actual.is_empty() && actual.chars().count() + 1 + palabra.chars().count() > ancho {
            lineas.push(std::mem::take(&mut actual));
        }
        if !actual.is_empty() {
            actual.push(' ');
        }
        actual.push_str(palabra);
    }
    if !actual.is_empty() {
        lineas.push(actual);
    }
    lineas
}

/// Arma el PDF del rótulo. `origen` es el nombre de la agencia desde donde se envía.
pub fn rotulo_pdf(p: &Pedido, agencia: Option<&Agencia>, origen: Option<&str>) -> Vec<u8> {
    // (tamaño de letra, negrita, texto)
    let mut lineas: Vec<(u32, bool, String)> = vec![
        (9, false, "ENVÍO POR SHALOM".into()),
        (9, false, String::new()),
        (10, true, "PARA".into()),
    ];
    let nombre = p
        .destinatario
        .nombre
        .clone()
        .unwrap_or_else(|| "(sin nombre)".into());
    for l in partir(&nombre.to_uppercase(), 22) {
        lineas.push((18, true, l));
    }
    lineas.push((
        12,
        false,
        format!(
            "{} {}",
            p.destinatario.tipo_documento.texto(),
            p.destinatario.documento
        ),
    ));
    lineas.push((12, false, format!("Cel. {}", p.destinatario.celular)));
    lineas.push((9, false, String::new()));
    lineas.push((10, true, "AGENCIA DE DESTINO".into()));
    let destino = agencia
        .map(|a| a.nombre.clone())
        .or_else(|| p.agencia_destino_texto.clone())
        .unwrap_or_else(|| "(falta elegir)".into());
    for l in partir(&destino, 32) {
        lineas.push((15, true, l));
    }
    if let Some(a) = agencia {
        let lugar = [&a.distrito, &a.provincia, &a.departamento]
            .iter()
            .filter(|x| !x.is_empty())
            .map(|x| x.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        if !lugar.is_empty() {
            lineas.push((11, false, lugar));
        }
    }
    lineas.push((9, false, String::new()));
    if let Some(o) = origen.filter(|o| !o.trim().is_empty()) {
        lineas.push((10, false, format!("Desde: {o}")));
    }
    lineas.push((10, false, format!("Pedido: {}", p.codigo)));
    lineas.push((10, false, format!("Paquete: {}", p.paquete.texto())));
    if let Some(g) = &p.guia {
        lineas.push((
            12,
            true,
            format!("Orden {} · Código {}", g.numero, g.codigo),
        ));
    }
    if let Some(d) = p.detalle.as_deref().filter(|d| !d.trim().is_empty()) {
        for l in partir(&format!("Contenido: {d}"), 40).into_iter().take(2) {
            lineas.push((9, false, l));
        }
    }

    // Contenido de la página (A6: 298 x 420 puntos).
    let mut c = String::from("0.5 w 14 14 270 392 re S\n");
    let mut y = 404.0_f64;
    for (tam, negrita, t) in &lineas {
        y -= *tam as f64 * 1.35;
        if !t.is_empty() {
            c.push_str(&format!(
                "BT /{} {} Tf 24 {:.1} Td ({}) Tj ET\n",
                if *negrita { "F2" } else { "F1" },
                tam,
                y,
                texto_pdf(t)
            ));
        }
    }
    c.push_str(&format!(
        "BT /F1 7 Tf 24 24 Td ({}) Tj ET\n",
        texto_pdf("Hecho con shalom-kit. No es el rótulo oficial de Shalom.")
    ));

    let objetos = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 298 420] /Resources << /Font << /F1 4 0 R /F2 5 0 R >> >> /Contents 6 0 R >>".to_string(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_string(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_string(),
        format!("<< /Length {} >>\nstream\n{}endstream", c.len(), c),
    ];
    let mut pdf = String::from("%PDF-1.4\n");
    let mut posiciones = Vec::new();
    for (i, o) in objetos.iter().enumerate() {
        posiciones.push(pdf.len());
        pdf.push_str(&format!("{} 0 obj\n{}\nendobj\n", i + 1, o));
    }
    let xref = pdf.len();
    pdf.push_str(&format!(
        "xref\n0 {}\n0000000000 65535 f \n",
        objetos.len() + 1
    ));
    for pos in posiciones {
        pdf.push_str(&format!("{pos:010} 00000 n \n"));
    }
    pdf.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objetos.len() + 1
    ));
    pdf.into_bytes()
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::prueba::{catalogo, pedido};
    use crate::tipos::Guia;

    #[test]
    fn arma_un_pdf_valido_sin_la_clave() {
        let mut p = pedido("A1B2");
        p.guia = Some(Guia {
            numero: "104167642".into(),
            codigo: "9DPK".into(),
        });
        let cat = catalogo();
        let pdf = rotulo_pdf(&p, cat.first(), Some("EJEMPLO Arequipa Cayma"));
        let texto = String::from_utf8_lossy(&pdf);
        assert!(texto.starts_with("%PDF-1.4"));
        assert!(texto.trim_end().ends_with("%%EOF"));
        assert!(texto.contains("ROSA QUISPE"));
        assert!(texto.contains("Orden 104167642"));
        assert!(texto.contains("EJEMPLO Arequipa Cerro Colorado"));
        assert!(!texto.contains("9812"), "el rótulo no debe llevar la clave");
        // La tabla xref apunta al inicio de cada objeto.
        let xref: usize = texto
            .rsplit("startxref\n")
            .next()
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(texto[xref..].starts_with("xref"));
        let primera = texto[xref..].lines().nth(3).unwrap();
        let pos: usize = primera[..10].parse().unwrap();
        assert!(texto[pos..].starts_with("1 0 obj"));
    }

    #[test]
    fn escapa_tildes_y_parentesis() {
        assert_eq!(texto_pdf("Zamácola (Ñ)"), "Zam\\341cola \\(\\321\\)");
    }
}
