//! Tracker e semeador locais com conteúdo de exemplo, só em 127.0.0.1.
//!
//! `cargo run -p correnteza-motor --example demo -- <pasta>` cria os arquivos e `<pasta>/fotos-da-serra.torrent`,
//! escreve o caminho dele na saída e semeia até Ctrl-C.

#[path = "../tests/apoio/mod.rs"]
mod apoio;

use std::path::Path;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pasta = std::env::args().nth(1).ok_or("uso: demo <pasta>")?;
    let pasta = Path::new(&pasta);
    let _tracker = apoio::Tracker::iniciar();
    let origem = apoio::gerar_arquivos(&pasta.join("origem"), "fotos-da-serra", 4 << 20);
    let torrent = pasta.join("fotos-da-serra.torrent");
    apoio::criar_torrent(&origem, &torrent).await;
    let semeador = apoio::semear(&pasta.join("semeador"), &torrent, &pasta.join("origem")).await;
    println!("{}", torrent.display());
    tokio::signal::ctrl_c().await?;
    semeador.fechar().await?;
    Ok(())
}
