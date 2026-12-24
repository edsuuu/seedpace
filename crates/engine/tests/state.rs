//! Estado estragado por fora: o app abre, não apaga nem muda arquivo, e diz o que houve.
#![allow(clippy::unwrap_used, reason = "código de teste")]

mod support;

use seedpace_core::{Error, State};
use support::*;

/// Um torrent completo, que semeou o que já estava no destino, com o motor ainda aberto.
async fn complete() -> (Scenario, Vec<(std::path::PathBuf, String)>) {
    let scene = scenario().await;
    copy_dir(&scene.origin, &scene.destination.join("fotos-da-serra"));
    let add_options = confirming(&scene.destination);
    scene
        .engine
        .add(scene.preview.id, add_options)
        .await
        .unwrap();
    wait_for_state(&scene.engine, scene.preview.id, State::Seeding).await;
    let before = hashes(&scene.destination);
    (scene, before)
}

/// Cada lixo no lugar da lista: `[`, texto cortado, outro formato, JSON fundo e binário.
#[test]
fn list_damaged_in_several_ways_uses_the_backup() {
    with_network(|| async {
        let scene = scenario().await;
        let id = scene.preview.id;
        scene
            .engine
            .add(id, to_dir(&scene.destination))
            .await
            .unwrap();
        scene.engine.close().await.unwrap();
        let main_path = scene.state.join("seedpace.json");
        let good = std::fs::read(&main_path).unwrap();
        let deep = "[".repeat(1 << 20).into_bytes();
        let junk_cases = [
            Vec::new(),
            b"null".to_vec(),
            b"{\"torrents\":[]}".to_vec(),
            good[..good.len() / 2].to_vec(),
            deep,
            content(3, 4096),
        ];
        for junk in junk_cases {
            std::fs::write(&main_path, &junk).unwrap();
            let engine = open(&scene.state).await;
            wait_for_state(&engine, id, State::Downloading).await;
            engine.close().await.unwrap();
            let set_aside = scene.state.join("seedpace.json.corrupt");
            assert_eq!(
                std::fs::read(set_aside).unwrap(),
                junk,
                "o estragado fica guardado"
            );
        }
    });
}

/// `session.json` é da librqbit: estragado, não muda o que o app sabe.
#[test]
fn damaged_session_json_neither_loses_a_torrent_nor_changes_a_file() {
    with_network(|| async {
        let (scene, before) = complete().await;
        let id = scene.preview.id;
        scene.engine.close().await.unwrap();
        let session = scene.state.join("librqbit/session.json");
        for junk in [&b"{"[..], b"{\"torrents\":{\"0\":{}}}", &[0xff; 3]] {
            std::fs::write(&session, junk).unwrap();
            let engine = open(&scene.state).await;
            wait_for_state(&engine, id, State::Seeding).await;
            assert_eq!(engine.snapshot().torrents.len(), 1);
            assert_eq!(summary(&engine, id).downloaded, scene.preview.total);
            engine.close().await.unwrap();
        }
        assert_eq!(hashes(&scene.destination), before);
    });
}

/// A librqbit acredita no mapa que diz "falta": o app pode mostrar incompleto o que está inteiro.
/// Nada se perde, e "Verificar de novo" diz a verdade.
#[test]
fn damaged_map_changes_no_file_and_verifying_again_recovers() {
    with_network(|| async {
        let (scene, before) = complete().await;
        let id = scene.preview.id;
        scene.engine.close().await.unwrap();
        let piece_map = scene.state.join(format!("librqbit/{id}.bitv"));
        assert!(piece_map.exists(), "o cenário precisa do mapa");
        for junk in [&b""[..], b"{", &[0; 64], &[0xff; 3]] {
            std::fs::write(&piece_map, junk).unwrap();
            let engine = open(&scene.state).await;
            assert_eq!(engine.snapshot().torrents.len(), 1);
            engine.verify(id).await.unwrap();
            wait_for_state(&engine, id, State::Seeding).await;
            assert_eq!(summary(&engine, id).downloaded, scene.preview.total);
            engine.close().await.unwrap();
        }
        assert_eq!(hashes(&scene.destination), before);
    });
}

/// A direção perigosa: o mapa diz que tudo chegou e falta um arquivo inteiro. Ao reabrir, a librqbit
/// 9.1.0 acredita (a amostra dela ignora o hash que não bate); quem desmente é "Verificar de novo".
#[test]
fn map_claiming_everything_is_ready_is_disproved_by_verifying_again() {
    with_network(|| async {
        let scene = scenario().await;
        let root = scene.destination.parent().unwrap();
        let id = scene.preview.id;
        let (part, has) = start_partial_seeder(root, &scene.torrent, &scene.origin).await;
        scene
            .engine
            .add(id, to_dir(&scene.destination))
            .await
            .unwrap();
        wait_for(&scene.engine, id, "a parte", |r| {
            r.torrents[0].state == State::Downloading && r.torrents[0].downloaded == has
        })
        .await;
        scene.engine.close().await.unwrap();
        part.close().await.unwrap();
        let piece_map = scene.state.join(format!("librqbit/{id}.bitv"));
        let size = std::fs::metadata(&piece_map).unwrap().len() as usize;
        std::fs::write(&piece_map, vec![0xff; size]).unwrap();

        let engine = open(&scene.state).await;
        engine.verify(id).await.unwrap();

        wait_for_state(&engine, id, State::Downloading).await;
        assert!(summary(&engine, id).downloaded < scene.preview.total);
    });
}

/// Sem lista, reserva nem `session.json` não há de onde tirar o torrent: o app abre vazio,
/// e os arquivos, a cópia do `.torrent` e os estragados continuam no disco.
#[test]
fn everything_damaged_opens_empty_without_deleting_anything() {
    with_network(|| async {
        let (scene, before) = complete().await;
        let id = scene.preview.id;
        scene.engine.close().await.unwrap();
        for name in [
            "seedpace.json",
            "seedpace.json.bak",
            "librqbit/session.json",
        ] {
            std::fs::write(scene.state.join(name), "{").unwrap();
        }

        let engine = open(&scene.state).await;

        assert!(engine.snapshot().torrents.is_empty());
        assert_eq!(hashes(&scene.destination), before);
        assert!(scene.state.join(format!("torrents/{id}.torrent")).exists());
        assert!(scene.state.join("seedpace.json.corrupt").exists());
    });
}

#[test]
fn truncated_torrent_copy_is_rebuilt_and_without_any_the_error_says_what_to_do() {
    with_network(|| async {
        let (scene, before) = complete().await;
        let id = scene.preview.id;
        scene.engine.close().await.unwrap();
        let ours = scene.state.join(format!("torrents/{id}.torrent"));
        let whole = std::fs::read(&ours).unwrap();

        std::fs::write(&ours, &whole[..40]).unwrap();
        let engine = open(&scene.state).await;
        wait_for_state(&engine, id, State::Seeding).await;
        assert_eq!(std::fs::read(&ours).unwrap(), whole);
        engine.close().await.unwrap();

        std::fs::write(&ours, &whole[..40]).unwrap();
        std::fs::remove_file(scene.state.join(format!("librqbit/{id}.torrent"))).unwrap();
        let engine = open(&scene.state).await;
        let lost = summary(&engine, id);
        assert_eq!(lost.state, State::Failed);
        assert!(lost.error.unwrap().contains("adicione o .torrent de novo"));
        assert_eq!(hashes(&scene.destination), before);
    });
}

#[cfg(unix)]
#[test]
fn unreadable_dir_fails_without_deleting_and_recovers_on_retry() {
    use std::os::unix::fs::PermissionsExt;
    with_network(|| async {
        let (scene, before) = complete().await;
        let id = scene.preview.id;
        scene.engine.close().await.unwrap();
        let dir = scene.destination.join("fotos-da-serra");
        let set_mode = |mode| {
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        set_mode(0o000);

        let engine = open(&scene.state).await;
        let state = summary(&engine, id).state;
        let deleted = engine.verify(id).await;
        set_mode(0o755);

        assert_eq!(state, State::Failed);
        assert!(
            matches!(deleted, Err(Error::Disk(_) | Error::Engine(_))),
            "{deleted:?}"
        );
        assert_eq!(hashes(&scene.destination), before);
        engine.resume(id).await.unwrap();
        wait_for_state(&engine, id, State::Seeding).await;
    });
}

#[test]
fn state_dir_that_is_not_a_dir_is_a_clear_error() {
    with_network(|| async {
        let temp = temp_dir();
        let file = temp.path().join("estado");
        std::fs::write(&file, "da pessoa").unwrap();
        let error = try_open(&file).await.err();
        assert!(matches!(error, Some(Error::Disk(_))), "{error:?}");
        assert_eq!(std::fs::read(&file).unwrap(), b"da pessoa");
    });
}

/// Estado do tempo em que o projeto se chamava Correnteza: nada dele é lido nem mudado, e os torrents
/// voltam da lista da librqbit, sem semear nem baixar até a pessoa mandar.
#[test]
fn old_format_state_is_left_untouched() {
    with_network(|| async {
        let (scene, before) = complete().await;
        let id = scene.preview.id;
        scene.engine.close().await.unwrap();
        for ours in ["seedpace.json", "seedpace.json.bak", "snapshot.json"] {
            std::fs::remove_file(scene.state.join(ours)).unwrap();
        }
        let old_state = format!(
            "{{\"sessao_aberta\": false, \"torrents\": [{{\"id\": \"{id}\", \"intencao\": \"rodar\"}}]}}"
        );
        let old_files = [
            ("correnteza.json", old_state.as_str()),
            ("correnteza.json.bak", old_state.as_str()),
            ("retrato.json", "{\"serie\": 7, \"torrents\": []}"),
        ];
        for (name, text) in old_files {
            std::fs::write(scene.state.join(name), text).unwrap();
        }

        let engine = open(&scene.state).await;
        wait_for_state(&engine, id, State::Completed).await;
        assert_eq!(engine.snapshot().torrents.len(), 1);
        engine.close().await.unwrap();

        for (name, text) in old_files {
            let now = std::fs::read_to_string(scene.state.join(name)).unwrap();
            assert_eq!(now, text, "{name} changed");
        }
        assert!(scene.state.join("seedpace.json").exists());
        assert_eq!(hashes(&scene.destination), before);
    });
}
