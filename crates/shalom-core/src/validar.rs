//! Validaciones de pedidos antes de subirlos a Shalom Pro.

use std::collections::{BTreeMap, HashMap};

use crate::agencias::buscar_incluyendo_cerradas;
use crate::tipos::{Agencia, Pedido, Problema, TipoDocumento};

/// Deja solo dígitos. `"987 654 321"` → `"987654321"`.
pub fn solo_digitos(texto: &str) -> String {
    texto.chars().filter(char::is_ascii_digit).collect()
}

/// Normaliza un celular peruano a 9 dígitos (quita +51, espacios y guiones).
pub fn normalizar_celular(texto: &str) -> String {
    let d = solo_digitos(texto);
    if d.len() == 11 && d.starts_with("51") {
        d[2..].to_string()
    } else {
        d
    }
}

pub fn celular_valido(texto: &str) -> bool {
    let c = normalizar_celular(texto);
    c.len() == 9 && c.starts_with('9')
}

pub fn documento_valido(tipo: TipoDocumento, documento: &str) -> bool {
    let d = documento.trim();
    match tipo {
        TipoDocumento::Dni => d.len() == 8 && d.bytes().all(|b| b.is_ascii_digit()),
        TipoDocumento::Ruc => {
            d.len() == 11
                && d.bytes().all(|b| b.is_ascii_digit())
                && ["10", "15", "17", "20"].iter().any(|p| d.starts_with(p))
                && ruc_digito_ok(d)
        }
        TipoDocumento::Ce => {
            (8..=12).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_alphanumeric())
        }
    }
}

/// Dígito verificador del RUC (módulo 11).
fn ruc_digito_ok(ruc: &str) -> bool {
    const PESOS: [u32; 10] = [5, 4, 3, 2, 7, 6, 5, 4, 3, 2];
    let d: Vec<u32> = ruc.bytes().map(|b| u32::from(b - b'0')).collect();
    let suma: u32 = PESOS.iter().zip(&d).map(|(p, x)| p * x).sum();
    let esperado = match 11 - (suma % 11) {
        10 => 0,
        11 => 1,
        x => x,
    };
    esperado == d[10]
}

/// Shalom rechaza claves de 4 dígitos consecutivas ("1234", "4321").
/// También rechazamos las repetidas ("1111") porque son fáciles de adivinar.
/// Devuelve el motivo, o `None` si la clave sirve.
pub fn problema_clave(clave: Option<&str>) -> Option<&'static str> {
    let Some(c) = clave.filter(|c| !c.is_empty()) else {
        return Some("Falta la clave de recojo de 4 dígitos.");
    };
    if c.len() != 4 || !c.bytes().all(|b| b.is_ascii_digit()) {
        return Some("La clave debe tener exactamente 4 dígitos.");
    }
    let n: Vec<i32> = c.bytes().map(|b| i32::from(b - b'0')).collect();
    let asc = n.windows(2).all(|w| w[1] == w[0] + 1);
    let desc = n.windows(2).all(|w| w[1] == w[0] - 1);
    if asc || desc {
        return Some("Shalom no acepta claves consecutivas (como 1234 o 4321).");
    }
    if n.iter().all(|x| *x == n[0]) {
        return Some("Evita claves repetidas como 1111: son fáciles de adivinar.");
    }
    None
}

/// Propone una clave válida: los últimos 4 dígitos del documento si sirven,
/// si no, una derivada del documento (siempre la misma para el mismo documento).
pub fn sugerir_clave(documento: &str) -> String {
    let d = solo_digitos(documento);
    if d.len() >= 4 {
        let ult = &d[d.len() - 4..];
        if problema_clave(Some(ult)).is_none() {
            return ult.to_string();
        }
    }
    // Derivación simple y determinista: así la prueba es reproducible y no hace falta azar.
    let mut semilla: u64 = d
        .bytes()
        .fold(7, |acc, b| acc.wrapping_mul(31).wrapping_add(u64::from(b)));
    loop {
        semilla = semilla
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let c = format!("{:04}", (semilla >> 33) % 10_000);
        if problema_clave(Some(&c)).is_none() {
            return c;
        }
    }
}

pub fn validar_numero_guia(numero: &str, codigo: &str) -> Vec<Problema> {
    let mut p = Vec::new();
    if !((8..=12).contains(&numero.len()) && numero.bytes().all(|b| b.is_ascii_digit())) {
        p.push(Problema::nuevo(
            "guia.numero",
            "El número de orden tiene de 8 a 12 dígitos.",
        ));
    }
    if !(codigo.len() == 4 && codigo.bytes().all(|b| b.is_ascii_alphanumeric())) {
        p.push(Problema::nuevo(
            "guia.codigo",
            "El código del ticket tiene 4 caracteres.",
        ));
    }
    p
}

/// Revisa que un pedido tenga lo que Shalom Pro exige antes de cargarlo.
/// Devuelve una lista vacía si está listo.
pub fn validar_pedido(pedido: &Pedido) -> Vec<Problema> {
    let mut p = Vec::new();
    let d = &pedido.destinatario;
    if !documento_valido(d.tipo_documento, &d.documento) {
        p.push(Problema::nuevo(
            "destinatario.documento",
            format!(
                "{} inválido: \"{}\".",
                d.tipo_documento.texto(),
                d.documento
            ),
        ));
    }
    if d.tipo_documento != TipoDocumento::Dni
        && d.nombre.as_deref().is_none_or(|n| n.trim().is_empty())
    {
        // Shalom solo autocompleta el nombre cuando reconoce un DNI en RENIEC.
        p.push(Problema::nuevo(
            "destinatario.nombre",
            "Con CE o RUC Shalom no autocompleta el nombre: escríbelo.",
        ));
    }
    if !celular_valido(&d.celular) {
        p.push(Problema::nuevo(
            "destinatario.celular",
            format!(
                "Celular inválido: \"{}\" (deben ser 9 dígitos y empezar en 9).",
                d.celular
            ),
        ));
    }
    if pedido
        .agencia_destino_id
        .as_deref()
        .is_none_or(str::is_empty)
    {
        p.push(Problema::nuevo(
            "agencia_destino_id",
            "Falta elegir la agencia de destino.",
        ));
    }
    if let Some(m) = problema_clave(pedido.clave.as_deref()) {
        p.push(Problema::nuevo("clave", m));
    }
    // `is_nan` también atrapa totales que no son número.
    if pedido.total.is_nan() || pedido.total < 0.0 {
        p.push(Problema::nuevo(
            "total",
            "El total debe ser un número mayor o igual a 0.",
        ));
    }
    if let Some(g) = &pedido.guia {
        p.extend(validar_numero_guia(&g.numero, &g.codigo));
    }
    p
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::prueba::pedido;
    use crate::tipos::Destinatario;

    #[test]
    fn normaliza_celulares() {
        assert_eq!(normalizar_celular("+51 987 654 321"), "987654321");
        assert!(celular_valido("987-654-321"));
        assert!(!celular_valido("98765432"));
        assert!(!celular_valido("087654321"));
    }

    #[test]
    fn valida_documentos() {
        assert!(documento_valido(TipoDocumento::Dni, "45678912"));
        assert!(!documento_valido(TipoDocumento::Dni, "4567891"));
        assert!(documento_valido(TipoDocumento::Ruc, "20512528458")); // RUC de Shalom Empresarial
        assert!(!documento_valido(TipoDocumento::Ruc, "20512528459"));
        assert!(documento_valido(TipoDocumento::Ce, "001234567"));
    }

    #[test]
    fn rechaza_claves_como_shalom() {
        assert!(problema_clave(Some("1234"))
            .unwrap()
            .contains("consecutivas"));
        assert!(problema_clave(Some("9876"))
            .unwrap()
            .contains("consecutivas"));
        assert!(problema_clave(Some("1111")).unwrap().contains("repetidas"));
        assert!(problema_clave(Some("12a4")).unwrap().contains("4 dígitos"));
        assert!(problema_clave(None).is_some());
        assert_eq!(problema_clave(Some("9812")), None);
    }

    #[test]
    fn sugiere_clave_valida_y_estable() {
        assert_eq!(sugerir_clave("45679872"), "9872");
        let c = sugerir_clave("40001234");
        assert_eq!(problema_clave(Some(&c)), None);
        assert_eq!(c, sugerir_clave("40001234"));
    }

    #[test]
    fn pedido_completo_sin_problemas() {
        assert!(validar_pedido(&pedido("A1B2")).is_empty());
    }

    #[test]
    fn explica_cada_problema() {
        let mut p = pedido("X");
        p.destinatario = Destinatario {
            tipo_documento: TipoDocumento::Ce,
            documento: "00123456".into(),
            nombre: None,
            celular: "12345".into(),
        };
        p.agencia_destino_id = None;
        p.clave = Some("1234".into());
        let campos: Vec<_> = validar_pedido(&p).into_iter().map(|x| x.campo).collect();
        for c in [
            "destinatario.nombre",
            "destinatario.celular",
            "agencia_destino_id",
            "clave",
        ] {
            assert!(campos.contains(&c.to_string()), "falta {c} en {campos:?}");
        }
    }

    #[test]
    fn mensaje_de_documento_legible() {
        let mut p = pedido("X");
        p.destinatario.documento = "123".into();
        assert_eq!(validar_pedido(&p)[0].mensaje, "DNI inválido: \"123\".");
    }
}

/// Revisa toda la hoja: lo de `validar_pedido` más lo que solo se ve mirando el catálogo
/// y los demás pedidos (agencia que no recibe envíos, pedidos repetidos).
/// Devuelve `{codigo: problemas}`, solo con los pedidos que tienen alguno.
pub fn revisar_pedidos(
    pedidos: &[Pedido],
    catalogo: &[Agencia],
) -> BTreeMap<String, Vec<Problema>> {
    let mut out = BTreeMap::new();
    let mut vistos: HashMap<String, &str> = HashMap::new();
    for p in pedidos {
        let mut pr = validar_pedido(p);
        // Agencia elegida que hoy no recibe envíos.
        if let Some(a) = p
            .agencia_destino_id
            .as_deref()
            .and_then(|id| catalogo.iter().find(|a| a.id == id))
            .filter(|a| a.recibe == Some(false))
        {
            pr.push(Problema::nuevo(
                "agencia_destino_id",
                format!(
                    "La agencia {} no recibe envíos ahora: elige otra.",
                    a.nombre
                ),
            ));
        }
        // Sin agencia porque lo que escribió el cliente es una agencia cerrada: decir el motivo.
        if p.agencia_destino_id.as_deref().is_none_or(str::is_empty) {
            if let Some(t) = &p.agencia_destino_texto {
                if let Some(c) = buscar_incluyendo_cerradas(catalogo, t, 1)
                    .into_iter()
                    .next()
                    .filter(|c| c.agencia.recibe == Some(false) && c.puntaje >= 1.0)
                {
                    if let Some(x) = pr.iter_mut().find(|x| x.campo == "agencia_destino_id") {
                        x.mensaje = format!(
                            "Falta elegir la agencia: \"{t}\" es {}, que no recibe envíos ahora. Elige otra cercana.",
                            c.agencia.nombre
                        );
                    }
                }
            }
        }
        // Mismo cliente, mismo destino, mismo detalle y mismo total que un pedido anterior.
        let destino = p
            .agencia_destino_id
            .clone()
            .or_else(|| p.agencia_destino_texto.clone())
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        let clave = format!(
            "{}|{}|{}|{:.2}",
            p.destinatario.documento,
            destino,
            p.detalle.as_deref().unwrap_or("").trim().to_lowercase(),
            p.total
        );
        match vistos.get(&clave) {
            Some(otro) if !p.destinatario.documento.is_empty() => pr.push(Problema::nuevo(
                "duplicado",
                format!("Parece repetido de {otro} (mismo cliente, destino, detalle y total). Si es otro pedido, cámbiale el detalle."),
            )),
            _ => {
                vistos.insert(clave, &p.codigo);
            }
        }
        if !pr.is_empty() {
            out.insert(p.codigo.clone(), pr);
        }
    }
    out
}

#[cfg(test)]
mod pruebas_lista {
    use super::*;
    use crate::prueba::{catalogo, pedido};

    #[test]
    fn dice_por_que_falta_la_agencia_si_esta_cerrada() {
        let mut cat = catalogo();
        cat[0].recibe = Some(false);
        let mut p = pedido("P16");
        p.agencia_destino_id = None;
        p.agencia_destino_texto = Some(cat[0].nombre.clone());
        let r = revisar_pedidos(&[p.clone()], &cat);
        let m = &r["P16"][0].mensaje;
        assert!(m.contains("no recibe envíos"), "{m}");
        // Con la agencia cerrada ya elegida, también lo dice.
        p.agencia_destino_id = Some(cat[0].id.clone());
        let r = revisar_pedidos(&[p], &cat);
        assert!(r["P16"]
            .iter()
            .any(|x| x.mensaje.contains("no recibe envíos")));
    }

    #[test]
    fn senala_pedidos_repetidos_aunque_cambie_el_codigo() {
        let a = pedido("P01");
        let mut b = pedido("P18");
        b.destinatario = a.destinatario.clone();
        let mut c = pedido("P19");
        c.detalle = Some("otra cosa".into());
        let r = revisar_pedidos(&[a, b, c], &catalogo());
        assert!(!r.contains_key("P01") && !r.contains_key("P19"));
        assert_eq!(r["P18"][0].campo, "duplicado");
        assert!(r["P18"][0].mensaje.contains("P01"));
    }
}
