//! Prueba con Chrome real contra una página local con la misma forma que la de Shalom.
//! Si no hay Chrome (variable CHROME o uno instalado), la prueba se salta.
//! Para probar contra Shalom de verdad usa: shalom-kit rastrear <numero> <codigo>

use std::time::Duration;

use shalom_core::EstadoEnvio;
use shalom_rastreo::{rastrear, ErrorRastreo, Opciones};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const PAGINA: &str = include_str!("paginas/rastrea.html");

async fn servir() -> String {
    let oyente = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dir = oyente.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = oyente.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut b = [0u8; 2048];
                let _ = s.read(&mut b).await;
                let r = format!("HTTP/1.1 200 OK\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{PAGINA}", PAGINA.len());
                let _ = s.write_all(r.as_bytes()).await;
            });
        }
    });
    format!("http://{dir}/rastrea")
}

fn hay_chrome() -> bool {
    std::env::var("CHROME")
        .map(|r| std::path::Path::new(&r).exists())
        .unwrap_or(false)
}

#[tokio::test]
async fn rastrea_en_pagina_con_forma_de_shalom() {
    if !hay_chrome() {
        eprintln!("Sin CHROME: prueba saltada.");
        return;
    }
    let url = servir().await;
    let op = Opciones {
        url,
        timeout: Duration::from_secs(10),
        ..Opciones::default()
    };

    let r = rastrear("104167642", "9dpk", &op).await;
    assert!(r.ok, "{r:?}");
    assert_eq!(r.estado, Some(EstadoEnvio::EnDestino));
    assert_eq!(r.desde.as_deref(), Some("14/11/26 16:40"));

    let r = rastrear("11111111", "AB12", &op).await;
    assert_eq!(r.error, Some(ErrorRastreo::NoEncontrada));

    let r = rastrear("22222222", "AB12", &op).await;
    assert_eq!(r.error, Some(ErrorRastreo::Bloqueado));

    let r = rastrear("33333333", "AB12", &op).await;
    assert_eq!(
        (r.estado, r.aviso.as_deref()),
        (None, Some("Lluvias en la ruta"))
    );
}
