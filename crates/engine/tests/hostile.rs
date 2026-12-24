//! Entrada hostil: `.torrent` feito para escrever fora da pasta, estourar a memória ou derrubar o processo.
#![allow(clippy::unwrap_used, reason = "test code")]

mod support;

use std::{path::Path, time::Duration};

use seedpace_core::{Error, Source};
use support::*;

fn text(value: &[u8]) -> Vec<u8> {
    let mut field = format!("{}:", value.len()).into_bytes();
    field.extend(value);
    field
}

/// `.torrent` de um arquivo dentro de uma pasta, escrito à mão: a librqbit não cria um assim.
/// Com o mapa de pedaços certo, para só o caminho ter defeito.
fn torrent(name: &str, parts: &[&str]) -> Vec<u8> {
    let parts: Vec<u8> = parts.iter().flat_map(|p| text(p.as_bytes())).collect();
    let mut bytes = b"d4:infod5:filesld6:lengthi10e4:pathl".to_vec();
    bytes.extend(parts);
    bytes.extend(b"eee4:name");
    bytes.extend(text(name.as_bytes()));
    bytes.extend(b"12:piece lengthi16384e6:pieces20:hhhhhhhhhhhhhhhhhhhhee");
    bytes
}

/// Tudo que existe embaixo de `root`, inclusive pasta vazia e link.
fn tree(root: &Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                dirs.push(entry.path());
            }
            found.push(entry.path());
        }
    }
    found.sort();
    found
}

/// Escreve cada caso fora da área vigiada, tenta adicionar e confere que nada nasceu em `root`,
/// onde moram o destino e tudo o que um `..` alcançaria.
fn all_rejected(cases: impl FnOnce(&Path) -> Vec<(String, Vec<u8>)>) {
    with_network(|| async {
        let scene = scenario().await;
        let root = temp_dir();
        let destination = root.path().join("a/b/destination");
        std::fs::create_dir_all(&destination).unwrap();
        let before = tree(root.path());
        let files = scene.destination.parent().unwrap();
        for (case, bytes) in cases(root.path()) {
            let torrent = files.join("hostile.torrent");
            std::fs::write(&torrent, bytes).unwrap();
            let result = scene.engine.preview(Source::File(torrent)).await;
            if let Ok(preview) = &result {
                let added = scene.engine.add(preview.id, to_dir(&destination)).await;
                tokio::time::sleep(Duration::from_secs(1)).await;
                panic!("{case}: the preview passed; adding gave {added:?}");
            }
            assert!(
                matches!(
                    result,
                    Err(Error::PathRejected { .. } | Error::InvalidTorrent(_))
                ),
                "{case}: {result:?}"
            );
            assert_eq!(
                tree(root.path()),
                before,
                "{case}: something was created on disk"
            );
        }
        assert!(scene.engine.snapshot().torrents.is_empty());
    });
}

#[test]
fn every_form_of_dangerous_path_is_rejected_and_nothing_is_created() {
    all_rejected(|root| {
        let absolute = root.join("outside.txt").display().to_string();
        let long = "a".repeat(256);
        let names: [(&str, &str, &[&str]); 16] = [
            ("name ..", "..", &["a"]),
            ("name .", ".", &["a"]),
            ("absolute name", &absolute, &["a"]),
            ("name with slash", "x/../../..", &["a"]),
            ("name with backslash", "..\\..", &["a"]),
            ("..", "x", &["..", "..", "outside.txt"]),
            ("absolute", "x", &[&absolute]),
            ("leading slash", "x", &["/", "outside.txt"]),
            ("slash inside", "x", &["../../outside.txt"]),
            ("backslash", "x", &["..\\..\\outside.txt"]),
            ("empty", "x", &["", "a"]),
            ("dot", "x", &[".", "a"]),
            ("no component", "x", &[]),
            ("nul byte", "x", &["a\0b"]),
            ("control character", "x", &["a\u{1b}[2Jb"]),
            ("256 bytes", "x", &[&long]),
        ];
        names
            .iter()
            .map(|(case, name, parts)| ((*case).to_owned(), torrent(name, parts)))
            .collect()
    });
}

/// Cada corte de um `.torrent` bom, listas sem fim e lixo: recusa, nunca queda do processo.
#[test]
fn truncated_deep_or_junk_bencode_is_rejected_without_crashing() {
    all_rejected(|_| {
        let good = torrent("fotos", &["a.txt"]);
        let cuts = (0..good.len()).map(|end| (format!("cut at {end}"), good[..end].to_vec()));
        let deep = |opening: &str, times: usize| {
            let mut bytes = b"d4:info".to_vec();
            bytes.extend(opening.repeat(times).bytes());
            bytes
        };
        cuts.chain([
            ("endless lists".to_owned(), deep("l", 4 << 20)),
            ("endless dictionaries".to_owned(), deep("d1:a", 1 << 20)),
            (
                "huge text length".to_owned(),
                b"d4:info99999999999999999999:x".to_vec(),
            ),
            ("junk".to_owned(), content(7, 1 << 20)),
        ])
        .collect()
    });
}

#[test]
fn torrent_of_33_mib_is_rejected_even_with_a_valid_start() {
    with_network(|| async {
        let scene = scenario().await;
        let big = scene.destination.parent().unwrap().join("big.torrent");
        let mut bytes = std::fs::read(&scene.torrent).unwrap();
        bytes.resize(33 << 20, 0);
        std::fs::write(&big, bytes).unwrap();
        let error = scene.engine.preview(Source::File(big)).await.unwrap_err();
        assert!(error.to_string().contains("32 MiB"), "{error}");
    });
}

/// Arquivo sem fim (um dispositivo ou um pipe) no lugar do `.torrent` não é lido.
#[cfg(unix)]
#[test]
fn device_in_place_of_the_torrent_is_rejected() {
    with_network(|| async {
        let scene = scenario().await;
        let link = scene.destination.parent().unwrap().join("zero.torrent");
        std::os::unix::fs::symlink("/dev/zero", &link).unwrap();
        assert!(scene.engine.preview(Source::File(link)).await.is_err());
    });
}

/// As regras de nome do Windows não valem aqui: recusar seria quebrar torrent legítimo.
#[cfg(unix)]
#[test]
fn dir_named_e_t_and_file_with_a_colon_download() {
    with_network(|| async {
        let temp = temp_dir();
        let root = temp.path();
        let origin = root.join("origin/E.T.");
        std::fs::create_dir_all(&origin).unwrap();
        for (n, name) in ["a: b.txt", "CON", "fim.", "o que?.txt"].iter().enumerate() {
            std::fs::write(origin.join(name), content(n as u64 + 1, 50_000)).unwrap();
        }
        let torrent = root.join("et.torrent");
        make_torrent(&origin, &torrent).await;
        let seeder = start_seeder(&root.join("seeder"), &torrent, &root.join("origin")).await;
        let (engine, destination) = (open(&root.join("state")).await, root.join("destination"));
        std::fs::create_dir(&destination).unwrap();
        let id = engine.preview(Source::File(torrent)).await.unwrap().id;

        engine.add(id, to_dir(&destination)).await.unwrap();

        wait_for_state(&engine, id, seedpace_core::State::Seeding).await;
        assert_eq!(hashes(&destination.join("E.T.")), hashes(&origin));
        seeder.close().await.unwrap();
    });
}

/// `interval 0` faria o app perguntar sem parar: gasta o processador daqui e a banda de quem o
/// tracker apontar.
#[test]
fn tracker_asking_for_haste_is_not_called_nonstop() {
    with_network(|| async {
        let hostile = HostileTracker::start();
        let temp = temp_dir();
        let root = temp.path();
        let origin = generate_files(&root.join("origin"), "fotos-da-serra", 100_000);
        let bytes =
            seedpace_engine::create(&origin, vec![HostileTracker::url("haste")], Some(PIECE))
                .await
                .unwrap();
        let torrent = root.join("haste.torrent");
        std::fs::write(&torrent, bytes).unwrap();
        let destination = root.join("destination");
        std::fs::create_dir(&destination).unwrap();
        let engine = open(&root.join("state")).await;
        let id = engine.preview(Source::File(torrent)).await.unwrap().id;
        engine.add(id, to_dir(&destination)).await.unwrap();

        tokio::time::sleep(Duration::from_secs(5)).await;

        let requests = hostile.requests.load(std::sync::atomic::Ordering::Relaxed);
        assert!((2..=8).contains(&requests), "{requests} requests in 5 s");
    });
}
