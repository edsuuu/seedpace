//! `kill -9` no binário e `run` depois: nada de arquivo errado nem pedido esquecido.
#![allow(clippy::unwrap_used, reason = "test code")]
#![cfg(unix)]

mod common;
#[path = "../../engine/tests/support/mod.rs"]
mod support;

use common::{Running, succeed, text};
use seedpace_core::{Config, Preview, State};
use seedpace_engine::Engine;
use support::*;

const BYTES: usize = 3 << 20;

/// Semeador a 2 MiB/s, para dar tempo de matar o cliente no meio.
async fn start_slow_seeder(root: &std::path::Path, torrent: &std::path::Path) -> Engine {
    let seeder = start_seeder(&root.join("seeder"), torrent, &root.join("origin")).await;
    let config = seeder.snapshot().config.clone();
    seeder
        .configure(Config {
            up_limit: Some(2 << 20),
            ..config
        })
        .await
        .unwrap();
    seeder
}

/// Mata no meio do download e, se pedido, zera um trecho já baixado antes de `run`.
fn crash_and_resume(zero_out: bool) {
    with_network(|| async {
        let temp = temp_dir();
        let root = temp.path();
        let origin = generate_files(&root.join("origin"), "fotos-da-serra", BYTES);
        let torrent = root.join("fotos.torrent");
        make_torrent(&origin, &torrent).await;
        let (state, destination) = (root.join("state"), root.join("destination"));
        std::fs::create_dir(&destination).unwrap();
        let seeder = start_slow_seeder(root, &torrent).await;

        let download = ["download", text(&torrent), "--dir", text(&destination)];
        let running = Running::start(&state, &download);
        // Na conferência, `downloaded` são os bytes conferidos: sem o estado, a espera aceita antes de baixar.
        let middle = running.wait_for("halfway", |t| {
            t.state == State::Downloading && t.downloaded * 2 >= t.size
        });
        running.kill();
        assert!(
            middle.downloaded < middle.size,
            "killed halfway: {middle:?}"
        );

        if zero_out {
            let file = destination.join("fotos-da-serra/cachoeira.raw");
            let mut bytes = std::fs::read(&file).unwrap();
            let original = std::fs::read(origin.join("cachoeira.raw")).unwrap();
            let section = 100_000..400_000;
            assert_eq!(
                bytes[section.clone()],
                original[section.clone()],
                "had already arrived"
            );
            bytes[section].fill(0);
            std::fs::write(&file, bytes).unwrap();
        }

        let running = Running::start(&state, &["run"]);
        assert_eq!(running.next_snapshot().torrents[0].state, State::Verifying);
        running.wait_for_state(State::Seeding);
        running.interrupt();
        assert_eq!(hashes(&destination.join("fotos-da-serra")), hashes(&origin));
        seeder.close().await.unwrap();
    });
}

#[test]
fn killed_midway_verifies_and_completes() {
    crash_and_resume(false);
}

#[test]
fn killed_midway_with_a_zeroed_section_downloads_it_again() {
    crash_and_resume(true);
}

#[test]
fn magnet_killed_before_metadata_keeps_the_dir_and_the_files() {
    with_network(|| async {
        let temp = temp_dir();
        let root = temp.path();
        let origin = generate_files(&root.join("origin"), "fotos-da-serra", 1 << 20);
        let torrent = root.join("fotos.torrent");
        make_torrent(&origin, &torrent).await;
        let (state, destination) = (root.join("state"), root.join("destination"));
        std::fs::create_dir(&destination).unwrap();
        let preview: Preview =
            serde_json::from_str(&succeed(&state, &["files", text(&torrent), "--json"])).unwrap();
        let selected = &preview.files[1];
        let magnet = format!("magnet:?xt=urn:btih:{}&tr={}", preview.id, Tracker::url());

        let only = selected.index.to_string();
        let download = [
            "download",
            &magnet,
            "--dir",
            text(&destination),
            "--only",
            &only,
        ];
        let running = Running::start(&state, &download);
        running.wait_for_state(State::FetchingMetadata);
        running.kill();
        assert!(hashes(&destination).is_empty());

        let seeder = start_seeder(&root.join("seeder"), &torrent, &root.join("origin")).await;
        let running = Running::start(&state, &["run"]);
        running.wait_for_state(State::Seeding);
        running.interrupt();

        let downloaded = hashes(&destination.join("fotos-da-serra"));
        for (path, hash) in hashes(&origin) {
            assert_eq!(
                downloaded.contains(&(path.clone(), hash)),
                path == selected.path,
                "{}",
                path.display()
            );
        }
        // O `files` de um magnet que não estava na lista não o deixa lá.
        succeed(&state, &["remove", &preview.id.to_string()]);
        let output = succeed(&state, &["files", &magnet]);
        assert!(output.contains("mirante.raw"), "{output}");
        assert!(succeed(&state, &["list"]).contains("nenhum torrent"));
        seeder.close().await.unwrap();
    });
}

#[test]
fn stopped_magnet_exits_without_waiting_for_metadata_and_stays_stopped_when_it_arrives() {
    with_network(|| async {
        let temp = temp_dir();
        let root = temp.path();
        let origin = generate_files(&root.join("origin"), "fotos-da-serra", 1 << 20);
        let torrent = root.join("fotos.torrent");
        make_torrent(&origin, &torrent).await;
        let (state, destination) = (root.join("state"), root.join("destination"));
        std::fs::create_dir(&destination).unwrap();
        let preview: Preview =
            serde_json::from_str(&succeed(&state, &["files", text(&torrent), "--json"])).unwrap();
        let magnet = format!("magnet:?xt=urn:btih:{}&tr={}", preview.id, Tracker::url());

        // Sem semeador, os metadados não chegam: `succeed` reprova se o comando ficar esperando.
        let download = [
            "download",
            &magnet,
            "--stopped",
            "--dir",
            text(&destination),
        ];
        succeed(&state, &download);
        assert!(succeed(&state, &["list"]).contains(&preview.id.to_string()[..8]));

        let seeder = start_seeder(&root.join("seeder"), &torrent, &root.join("origin")).await;
        let running = Running::start(&state, &["run"]);
        let stopped = running.wait_for_state(State::Stopped);
        running.interrupt();
        assert!(
            !stopped.awaiting_choice,
            "the saved request holds: {stopped:?}"
        );
        // A librqbit cria os arquivos já no registro, ainda sem conteúdo.
        assert_eq!(stopped.downloaded, 0, "a stopped torrent does not download");
        let on_disk = hashes(&destination.join("fotos-da-serra"));
        assert!(hashes(&origin).iter().all(|file| !on_disk.contains(file)));
        seeder.close().await.unwrap();
    });
}
