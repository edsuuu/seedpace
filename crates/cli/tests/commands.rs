//! Cada comando pelo binário: saída, código de retorno e o que fica no disco.
#![allow(clippy::unwrap_used, reason = "test code")]
#![cfg(unix)]

mod common;
#[path = "../../engine/tests/support/mod.rs"]
mod support;

use std::{
    fs::{Permissions, set_permissions},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use common::{Running, rejected, seedpace, succeed, text};
use seedpace_core::{Preview, Snapshot, State};
use support::*;

/// Um `.torrent` de três arquivos e uma pasta de destino vazia, sem motor aberto neste processo.
struct Scene {
    temp: tempfile::TempDir,
    state: PathBuf,
    torrent: PathBuf,
    origin: PathBuf,
    destination: PathBuf,
}

impl Scene {
    async fn new(name: &str, bytes_per_file: usize) -> Self {
        let temp = temp_dir();
        let root = temp.path();
        let origin = generate_files(&root.join("origin"), name, bytes_per_file);
        let torrent = root.join(format!("{name}.torrent"));
        make_torrent(&origin, &torrent).await;
        let destination = root.join("destination");
        std::fs::create_dir(&destination).unwrap();
        Self {
            state: root.join("state"),
            temp,
            torrent,
            origin,
            destination,
        }
    }

    fn root(&self) -> &Path {
        self.temp.path()
    }

    fn preview(&self, torrent: &Path) -> Preview {
        serde_json::from_str(&succeed(&self.state, &["files", text(torrent), "--json"])).unwrap()
    }

    fn list(&self) -> Snapshot {
        serde_json::from_str(&succeed(&self.state, &["list", "--json"])).unwrap()
    }
}

fn index(preview: &Preview, name: &str) -> String {
    let file = preview.files.iter().find(|file| file.path.ends_with(name));
    file.unwrap().index.to_string()
}

#[test]
fn files_and_list_neither_open_the_engine_nor_change_anything() {
    with_network(|| async {
        let scene = Scene::new("fotos-da-serra", 100_000).await;

        assert!(succeed(&scene.state, &["list"]).contains("nenhum torrent"));
        assert_eq!(succeed(&scene.state, &["list", "--json"]), "");
        let output = succeed(&scene.state, &["files", text(&scene.torrent)]);
        assert!(output.contains("mirante.raw"), "{output}");
        assert_eq!(scene.preview(&scene.torrent).files.len(), 3);
        assert!(!scene.state.exists(), "nothing was created");
    });
}

#[test]
fn changes_are_saved_and_the_second_instance_exits_with_3() {
    with_network(|| async {
        let scene = Scene::new("fotos-da-serra", 100_000).await;
        let other = Scene::new("disco-ao-vivo-flac", 50_000).await;
        let state = &scene.state;
        for torrent in [&scene.torrent, &other.torrent] {
            let arguments = [
                "download",
                text(torrent),
                "--dir",
                text(&scene.destination),
                "--stopped",
            ];
            succeed(state, &arguments);
        }
        let (one, two) = (scene.preview(&scene.torrent), scene.preview(&other.torrent));
        let prefix = &one.id.to_string()[..8];
        assert_eq!(scene.list().torrents.len(), 2);
        assert_eq!(scene.list().torrents[0].state, State::Stopped);

        for command in ["pause", "resume", "verify", "remove"] {
            let error = rejected(state, &[command, "ffffffffffff"]);
            assert!(error.contains("ffffffffffff"), "{error}");
        }
        assert!(rejected(state, &["queue", "not-a-hash", "1"]).contains("not-a-hash"));
        assert!(rejected(state, &["pause", ""]).contains("lista"));
        assert_eq!(
            seedpace(state, &["queue", prefix, "0"]).status.code(),
            Some(2)
        );

        succeed(state, &["queue", &two.id.to_string(), "1"]);
        assert_eq!(scene.list().torrents[0].id, two.id);
        succeed(state, &["resume", prefix]);
        assert_ne!(scene.list().torrents[1].state, State::Stopped);
        succeed(state, &["pause", prefix]);
        assert_eq!(scene.list().torrents[1].state, State::Stopped);
        succeed(state, &["verify", prefix]);

        succeed(state, &["limit", "--down", "2M", "--up", "500K"]);
        let limits = scene.list().config;
        assert_eq!(limits.down_limit, Some(2 << 20));
        assert_eq!(limits.up_limit, Some(500 << 10));
        succeed(state, &["limit", "--up", "0"]);
        assert!(succeed(state, &["limit"]).contains("sem limite"));
        assert_eq!(scene.list().config.down_limit, Some(2 << 20));
        assert!(rejected(state, &["limit", "--down", "1K"]).contains("16 KiB"));
        assert_eq!(
            seedpace(state, &["limit", "--down", "plenty"])
                .status
                .code(),
            Some(2)
        );

        succeed(state, &["remove", prefix]);
        assert_eq!(scene.list().torrents.len(), 1);
        assert!(
            scene.destination.join("fotos-da-serra").exists(),
            "kept unless deletion is asked for"
        );

        let running = Running::start(state, &["run"]);
        running.next_snapshot();
        let output = seedpace(state, &["pause", &two.id.to_string()]);
        assert_eq!(output.status.code(), Some(3), "{output:?}");
        assert_eq!(
            scene.list().torrents.len(),
            1,
            "list does not compete for the lock"
        );
        running.interrupt();
    });
}

#[test]
fn foreign_file_is_used_only_with_confirmation() {
    with_network(|| async {
        let scene = Scene::new("fotos-da-serra", 100_000).await;
        let foreign = scene.destination.join("fotos-da-serra/trilha.raw");
        std::fs::create_dir_all(foreign.parent().unwrap()).unwrap();
        std::fs::write(&foreign, b"anotacoes da pessoa").unwrap();
        let before = sha256(&foreign);
        let download = [
            "download",
            text(&scene.torrent),
            "--dir",
            text(&scene.destination),
            "--exit-when-done",
        ];

        assert!(rejected(&scene.state, &download).contains("trilha.raw"));
        assert_eq!(sha256(&foreign), before);
        assert!(succeed(&scene.state, &["list"]).contains("nenhum torrent"));

        // O magnet é aceito na hora, e a recusa chega junto com os metadados.
        let seeder = start_seeder(
            &scene.root().join("seeder"),
            &scene.torrent,
            &scene.root().join("origin"),
        )
        .await;
        let id = scene.preview(&scene.torrent).id;
        let magnet = format!("magnet:?xt=urn:btih:{id}&tr={}", Tracker::url());
        let via_magnet = ["download", &magnet, "--dir", text(&scene.destination)];
        assert!(rejected(&scene.state, &via_magnet).contains("trilha.raw"));
        assert_eq!(sha256(&foreign), before);
        succeed(&scene.state, &["remove", &id.to_string()]);
        seeder.close().await.unwrap();
        let two = ["download", "a.torrent", "b.torrent", "--only", "0"];
        assert_eq!(seedpace(&scene.state, &two).status.code(), Some(2));

        // Com o conteúdo certo no lugar e a confirmação, nem precisa de quem semeie.
        std::fs::remove_dir_all(scene.destination.join("fotos-da-serra")).unwrap();
        copy_dir(&scene.origin, &scene.destination.join("fotos-da-serra"));
        let confirmed = [&download[..], &["--use-existing"]].concat();
        assert!(succeed(&scene.state, &confirmed).contains("100%"));
        assert_eq!(
            hashes(&scene.destination.join("fotos-da-serra")),
            hashes(&scene.origin)
        );
    });
}

/// Devolve a permissão mesmo se o teste falhar, senão a pasta temporária não sai.
struct ReadOnly(PathBuf);

impl Drop for ReadOnly {
    fn drop(&mut self) {
        set_permissions(&self.0, Permissions::from_mode(0o755)).ok();
    }
}

#[test]
fn removing_with_delete_takes_only_the_torrents_files_and_reports_what_stayed() {
    with_network(|| async {
        let scene = Scene::new("fotos-da-serra", 100_000).await;
        let dir = scene.destination.join("fotos-da-serra");
        // O que já existia e não foi escolhido, mais dois arquivos que não são do torrent.
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(scene.origin.join("trilha.raw"), dir.join("trilha.raw")).unwrap();
        std::fs::write(dir.join("notas.txt"), b"notas").unwrap();
        std::fs::write(scene.destination.join("outro.txt"), b"other").unwrap();
        let staying = [
            dir.join("trilha.raw"),
            dir.join("notas.txt"),
            scene.destination.join("outro.txt"),
        ];
        let before = staying.each_ref().map(|file| sha256(file));

        let seeder = start_seeder(
            &scene.root().join("seeder"),
            &scene.torrent,
            &scene.root().join("origin"),
        )
        .await;
        let preview = scene.preview(&scene.torrent);
        let only = format!(
            "{},{}",
            index(&preview, "cachoeira.raw"),
            index(&preview, "mirante.raw")
        );
        let download = [
            "download",
            text(&scene.torrent),
            "--dir",
            text(&scene.destination),
            "--only",
            &only,
            "--use-existing",
            "--exit-when-done",
        ];
        succeed(&scene.state, &download);
        seeder.close().await.unwrap();

        let locked_dir = ReadOnly(dir.join("dia 2"));
        set_permissions(&locked_dir.0, Permissions::from_mode(0o555)).unwrap();
        let id = preview.id.to_string();
        let error = rejected(&scene.state, &["remove", &id, "--delete-files"]);

        assert!(error.contains("mirante.raw"), "{error}");
        assert!(locked_dir.0.join("mirante.raw").exists());
        assert!(!dir.join("cachoeira.raw").exists());
        assert_eq!(staying.each_ref().map(|file| sha256(file)), before);
        assert!(scene.list().torrents.is_empty());
    });
}

#[test]
fn until_ratio_stops_the_torrent_at_the_target() {
    with_network(|| async {
        let scene = Scene::new("fotos-da-serra", 100_000).await;
        copy_dir(&scene.origin, &scene.destination.join("fotos-da-serra"));
        let download = [
            "download",
            text(&scene.torrent),
            "--dir",
            text(&scene.destination),
            "--use-existing",
            "--until-ratio",
            "0.5",
        ];
        let running = Running::start(&scene.state, &download);
        running.wait_for_state(State::Seeding);
        // Quem baixa dele é outro motor, na porta do semeador: o enviado passa do tamanho.
        let other = seedpace_engine::Engine::open(
            &scene.root().join("other"),
            Some(seedpace_core::Network::local_only(SEEDER_PORT)),
        )
        .await
        .unwrap();
        let id = other
            .preview(seedpace_core::Source::File(scene.torrent.clone()))
            .await
            .unwrap()
            .id;
        let copy = scene.root().join("copy");
        std::fs::create_dir(&copy).unwrap();
        other.add(id, to_dir(&copy)).await.unwrap();

        let torrent = running.wait_for_state(State::Completed);
        assert!(torrent.uploaded * 2 >= torrent.size, "{torrent:?}");
        other.close().await.unwrap();
        assert_eq!(
            seedpace(
                &scene.state,
                &["download", text(&scene.torrent), "--until-ratio", "0"]
            )
            .status
            .code(),
            Some(2)
        );
    });
}
