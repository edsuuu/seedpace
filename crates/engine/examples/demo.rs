//! Tracker e semeador locais com conteúdo de exemplo, só em 127.0.0.1.
//!
//! `cargo run -p seedpace-engine --example demo` cria os arquivos em `target/demo`, ou na pasta dada depois
//! de `--`, e semeia até Ctrl-C. A saída traz o `.torrent` e o magnet de cada um, já prontos para baixar.
//! A subida tem limite para dar tempo de ver o canal encher.

#[path = "../tests/support/mod.rs"]
mod support;

use std::path::{Path, PathBuf};

use seedpace_core::{Config, Network, Source};
use seedpace_engine::Engine;

const UP_LIMIT: u32 = 3 << 20;

/// Nome do torrent e, para cada arquivo, caminho e tamanho. Sem caminho, o torrent é um arquivo solto.
const CONTENT: [(&str, &[(&str, usize)]); 3] = [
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
    let dir = std::env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from("target/demo"), PathBuf::from);
    let origin = dir.join("origem");
    std::fs::create_dir_all(&origin)?;
    eprintln!("Preparando o conteúdo em {}...", dir.display());

    let _tracker = support::Tracker::start();
    let network = Some(Network::local_only(support::SEEDER_PORT));
    let seeder = Engine::open(&dir.join("semeador"), network).await?;
    let config = Config {
        up_limit: Some(UP_LIMIT),
        ..seeder.snapshot().config.clone()
    };
    seeder.configure(config).await?;

    // Só escreve na saída com tudo no ar: quem espera a primeira linha já pode baixar.
    let mut output = String::new();
    for (seed, (name, files)) in (1..).zip(CONTENT) {
        generate(&origin.join(name), files, seed)?;
        let torrent = dir.join(format!("{name}.torrent"));
        support::make_torrent(&origin.join(name), &torrent).await;
        let id = seeder.preview(Source::File(torrent.clone())).await?.id;
        seeder.add(id, support::confirming(&origin)).await?;
        support::wait_for_state(&seeder, id, seedpace_core::State::Seeding).await;
        let magnet = seeder.details(id).await?.magnet;
        output += &format!("{name}\n  {}\n  {magnet}\n", torrent.display());
    }
    print!("{output}");
    eprintln!("Semeando em 127.0.0.1. Ctrl-C encerra.");

    tokio::signal::ctrl_c().await?;
    seeder.close().await?;
    Ok(())
}

fn generate(root: &Path, files: &[(&str, usize)], seed: u64) -> std::io::Result<()> {
    for (index, (path, size)) in (0..).zip(files) {
        let file = match *path {
            "" => root.to_owned(),
            path => root.join(path),
        };
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(file, support::content(seed * 100 + index, *size))?;
    }
    Ok(())
}
