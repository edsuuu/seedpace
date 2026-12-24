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
    with_network(|| async {
        let temp = temp_dir();
        let root = temp.path();
        let origin = root.join("origem/fotos-da-serra");
        std::fs::create_dir_all(&origin).unwrap();
        for n in 0..600 {
            std::fs::write(origin.join(format!("{n:03}.raw")), content(n, 2000)).unwrap();
        }
        let torrent = root.join("muitos.torrent");
        make_torrent(&origin, &torrent).await;
        let destination = root.join("destino");
        std::fs::create_dir(&destination).unwrap();
        let seeder = start_seeder(&root.join("semeador"), &torrent, &root.join("origem")).await;

        let mut process = Command::new("sh")
            .args(["-c", "ulimit -S -n 256 && exec \"$0\" \"$@\""])
            .arg(env!("CARGO_BIN_EXE_seedpace"))
            .arg("--state")
            .arg(root.join("estado"))
            .args(["--local-only", &CLIENT_PORT.to_string(), "download"])
            .arg(&torrent)
            .arg("--dir")
            .arg(&destination)
            .arg("--exit-when-done")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let start = std::time::Instant::now();
        let output = loop {
            if let Some(output) = process.try_wait().unwrap() {
                break Some(output);
            }
            if start.elapsed() > DEADLINE {
                process.kill().ok();
                process.wait().ok();
                break None;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        assert!(output.is_some_and(|output| output.success()), "{output:?}");
        assert_eq!(hashes(&destination.join("fotos-da-serra")), hashes(&origin));
        seeder.close().await.unwrap();
    });
}
