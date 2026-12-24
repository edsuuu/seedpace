//! O fio inteiro pelo binário: criar o `.torrent`, baixar de um semeador local e comparar os arquivos.
#![allow(clippy::unwrap_used, reason = "test code")]

#[path = "../../engine/tests/support/mod.rs"]
mod support;

mod common;

use common::{seedpace, text};
use support::*;

#[test]
fn creates_downloads_and_the_files_match() {
    with_network(|| async {
        let temp = temp_dir();
        let root = temp.path();
        let origin = generate_files(&root.join("origin"), "fotos-da-serra", 3 << 20);
        let (torrent, state, destination) = (
            root.join("fotos.torrent"),
            root.join("state"),
            root.join("destination"),
        );
        std::fs::create_dir(&destination).unwrap();

        let create = [
            "create",
            text(&origin),
            "--tracker",
            &Tracker::url(),
            "-o",
            text(&torrent),
        ];
        let output = seedpace(&state, &create);
        assert!(output.status.success(), "{output:?}");
        let again = seedpace(&state, &create);
        assert_eq!(
            again.status.code(),
            Some(1),
            "does not replace what already exists"
        );

        let seeder = start_seeder(&root.join("seeder"), &torrent, &root.join("origin")).await;
        let download = [
            "download",
            text(&torrent),
            "--dir",
            text(&destination),
            "--exit-when-done",
        ];
        let output = seedpace(&state, &download);

        assert!(output.status.success(), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("100%"),
            "{output:?}"
        );
        assert_eq!(hashes(&destination.join("fotos-da-serra")), hashes(&origin));
        seeder.close().await.unwrap();
    });
}

#[test]
fn downloads_only_the_selected_files() {
    with_network(|| async {
        let temp = temp_dir();
        let root = temp.path();
        let origin = generate_files(&root.join("origin"), "fotos-da-serra", 1 << 20);
        let (torrent, destination) = (root.join("fotos.torrent"), root.join("destination"));
        std::fs::create_dir(&destination).unwrap();
        make_torrent(&origin, &torrent).await;
        let seeder = start_seeder(&root.join("seeder"), &torrent, &root.join("origin")).await;
        let preview = seeder
            .preview(seedpace_core::Source::File(torrent.clone()))
            .await
            .unwrap();
        let selected = &preview.files[1];

        let index = selected.index.to_string();
        let arguments = [
            "download",
            text(&torrent),
            "--dir",
            text(&destination),
            "--only",
            &index,
            "--exit-when-done",
        ];
        let output = seedpace(&root.join("state"), &arguments);

        assert!(output.status.success(), "{output:?}");
        let downloaded = hashes(&destination.join("fotos-da-serra"));
        let originals = hashes(&origin);
        for (path, hash) in &originals {
            let equal = downloaded.contains(&(path.clone(), hash.clone()));
            assert_eq!(equal, *path == selected.path, "{}", path.display());
        }
        seeder.close().await.unwrap();
    });
}

#[test]
fn error_exits_with_1_and_wrong_usage_with_2() {
    with_network(|| async {
        let temp = temp_dir();
        let state = temp.path().join("state");
        let missing = temp.path().join("missing.torrent");
        let output = seedpace(&state, &["download", text(&missing)]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("missing.torrent"),
            "{output:?}"
        );
        assert_eq!(seedpace(&state, &["download"]).status.code(), Some(2));
        let magnet = format!("magnet:?xt=urn:btih:{}", "0f".repeat(20));
        let output = seedpace(&state, &["download", &magnet]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("não traz tracker"),
            "{output:?}"
        );
    });
}
