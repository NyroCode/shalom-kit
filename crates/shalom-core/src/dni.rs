//! Leer la respuesta de un servicio de consulta de DNI que la tienda contrata con su
//! propio token. El kit no trae token ni servicio: quien despliega elige uno y lo
//! configura (ver `crates/shalom-worker/README.md`). Aquí solo se lee la respuesta,
//! aceptando las formas más comunes de esos servicios.

use serde_json::Value;

/// Nombre completo a partir de la respuesta JSON del servicio, si la trae.
pub fn nombre_desde_respuesta(v: &Value) -> Option<String> {
    let v = v.get("data").filter(|d| d.is_object()).unwrap_or(v);
    let campo = |nombres: &[&str]| {
        nombres
            .iter()
            .find_map(|n| v.get(*n).and_then(Value::as_str))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    if let Some(c) = campo(&["nombreCompleto", "nombre_completo", "fullName", "full_name"]) {
        return Some(c);
    }
    let partes: Vec<String> = [
        campo(&["nombres", "nombre", "names"]),
        campo(&["apellidoPaterno", "apellido_paterno", "paternalSurname"]),
        campo(&["apellidoMaterno", "apellido_materno", "maternalSurname"]),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!partes.is_empty()).then(|| partes.join(" "))
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::json;

    #[test]
    fn lee_formas_comunes() {
        let a =
            json!({"nombres": "ROSA", "apellidoPaterno": "QUISPE", "apellidoMaterno": "MAMANI"});
        assert_eq!(nombre_desde_respuesta(&a).unwrap(), "ROSA QUISPE MAMANI");
        let b = json!({"success": true, "data": {"nombre_completo": "ROSA QUISPE MAMANI"}});
        assert_eq!(nombre_desde_respuesta(&b).unwrap(), "ROSA QUISPE MAMANI");
        assert_eq!(
            nombre_desde_respuesta(&json!({"error": "no encontrado"})),
            None
        );
    }
}
