//! Tracker e semeador locais com conteúdo de exemplo, só em 127.0.0.1.
//!
//! `cargo run -p seedpace-engine --example demo` cria os arquivos em `target/demo`, ou na pasta dada depois
//! de `--`, e semeia até Ctrl-C. A saída traz o `.torrent` e o magnet de cada um, já prontos para baixar.
//! A subida tem limite para dar tempo de ver o canal encher.

#[path = "../tests/support/mod.rs"]
mod support;

use std::path::{Path, PathBuf};

use seedpace_core::{Config, Fonte, Rede};
use seedpace_engine::Motor;

const SUBIDA: u32 = 3 << 20;

/// Nome do torrent e, para cada arquivo, caminho e tamanho. Sem caminho, o torrent é um arquivo solto.
const CONTEUDO: [(&str, &[(&str, usize)]); 3] = [
    (
        "fotos-da-serra",
        &[
            ("cachoeira.raw", 4_195_304),
            ("trilha.raw", 4_196_304),
            ("dia 2/mirante.raw", 4_197_304),
        ],
    ),
    (
        "disco-ao-vivo-flac",
        &[
            ("01 abertura.flac", 7_340_051),
            ("02 rio acima.flac", 9_437_213),
            ("03 bis.flac", 8_388_701),
            ("encarte.txt", 1_843),
        ],
    ),
    ("distribuicao-exemplo.iso", &[("", 50_331_648)]),
];

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pasta = std::env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from("target/demo"), PathBuf::from);
    let origem = pasta.join("origem");
    std::fs::create_dir_all(&origem)?;
    eprintln!("Preparando o conteúdo em {}...", pasta.display());

    let _tracker = support::Tracker::iniciar();
    let rede = Some(Rede::so_local(support::PORTA_SEMEADOR));
    let semeador = Motor::abrir(&pasta.join("semeador"), rede).await?;
    let config = Config {
        limite_subida: Some(SUBIDA),
        ..semeador.retrato().config.clone()
    };
    semeador.configurar(config).await?;

    // Só escreve na saída com tudo no ar: quem espera a primeira linha já pode baixar.
    let mut saida = String::new();
    for (semente, (nome, arquivos)) in (1..).zip(CONTEUDO) {
        gerar(&origem.join(nome), arquivos, semente)?;
        let torrent = pasta.join(format!("{nome}.torrent"));
        support::criar_torrent(&origem.join(nome), &torrent).await;
        let id = semeador.previa(Fonte::Arquivo(torrent.clone())).await?.id;
        semeador
            .adicionar(id, support::confirmando(&origem))
            .await?;
        support::esperar_estado(&semeador, id, seedpace_core::Estado::Semeando).await;
        let magnet = semeador.detalhe(id).await?.magnet;
        saida += &format!("{nome}\n  {}\n  {magnet}\n", torrent.display());
    }
    print!("{saida}");
    eprintln!("Semeando em 127.0.0.1. Ctrl-C encerra.");

    tokio::signal::ctrl_c().await?;
    semeador.fechar().await?;
    Ok(())
}

fn gerar(raiz: &Path, arquivos: &[(&str, usize)], semente: u64) -> std::io::Result<()> {
    for (indice, (caminho, tamanho)) in (0..).zip(arquivos) {
        let arquivo = match *caminho {
            "" => raiz.to_owned(),
            caminho => raiz.join(caminho),
        };
        if let Some(pasta) = arquivo.parent() {
            std::fs::create_dir_all(pasta)?;
        }
        std::fs::write(arquivo, support::conteudo(semente * 100 + indice, *tamanho))?;
    }
    Ok(())
}
