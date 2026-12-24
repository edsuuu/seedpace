//! O binário com os limites que o sistema impõe.
#![allow(clippy::unwrap_used, reason = "código de teste")]
#![cfg(unix)]

#[path = "../../engine/tests/support/mod.rs"]
mod support;

use std::{process::Command, time::Duration};

use support::*;

/// App aberto pelo Finder começa com 256 arquivos abertos, e a librqbit segura um por arquivo do torrent.
#[test]
fn torrent_de_600_arquivos_conclui_com_limite_de_256_abertos() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let root = temporaria.path();
        let origem = root.join("origem/fotos-da-serra");
        std::fs::create_dir_all(&origem).unwrap();
        for n in 0..600 {
            std::fs::write(origem.join(format!("{n:03}.raw")), conteudo(n, 2000)).unwrap();
        }
        let torrent = root.join("muitos.torrent");
        criar_torrent(&origem, &torrent).await;
        let destination = root.join("destino");
        std::fs::create_dir(&destination).unwrap();
        let semeador = semear(&root.join("semeador"), &torrent, &root.join("origem")).await;

        let mut processo = Command::new("sh")
            .args(["-c", "ulimit -S -n 256 && exec \"$0\" \"$@\""])
            .arg(env!("CARGO_BIN_EXE_seedpace"))
            .arg("--state")
            .arg(root.join("estado"))
            .args(["--local-only", &PORTA_CLIENTE.to_string(), "download"])
            .arg(&torrent)
            .arg("--dir")
            .arg(&destination)
            .arg("--exit-when-done")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let comeco = std::time::Instant::now();
        let saida = loop {
            if let Some(saida) = processo.try_wait().unwrap() {
                break Some(saida);
            }
            if comeco.elapsed() > PRAZO {
                processo.kill().ok();
                processo.wait().ok();
                break None;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        assert!(saida.is_some_and(|saida| saida.success()), "{saida:?}");
        assert_eq!(hashes(&destination.join("fotos-da-serra")), hashes(&origem));
        semeador.fechar().await.unwrap();
    });
}
