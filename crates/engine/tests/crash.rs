//! Fechar, cair, perder a pasta e perder o estado: nenhum torrent some e nenhum arquivo fica estragado.
#![allow(clippy::unwrap_used, reason = "código de teste")]

mod support;

use std::path::{Path, PathBuf};

use seedpace_core::{Error, Source, State};
use support::*;

fn replace_in_state(state: &Path, from: &str, to: &str) {
    let path = state.join("seedpace.json");
    let text = std::fs::read_to_string(&path).unwrap();
    // No JSON, a barra invertida dos caminhos do Windows é escrita duas vezes.
    let written = |text: &str| text.replace('\\', r"\\");
    let from = written(from);
    assert!(text.contains(&from), "{from} is not in {text}");
    std::fs::write(path, text.replace(&from, &written(to))).unwrap();
}

fn session_is_clean(state: &Path) -> bool {
    std::fs::read_to_string(state.join("seedpace.json"))
        .unwrap()
        .contains("\"session_open\": false")
}

/// Com 300 KB a conferência pode acabar antes de o teste olhar: aí o torrent já espera a vez de rodar.
fn checking(state: State) -> bool {
    matches!(state, State::Verifying | State::Queued)
}

#[cfg(unix)]
fn piece_map(scene: &Scenario) -> PathBuf {
    scene
        .state
        .join(format!("librqbit/{}.bitv", scene.preview.id))
}

#[test]
fn closing_midway_and_reopening_continues_where_it_stopped() {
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
        wait_for(&scene.engine, id, "a parte", |snapshot| {
            let torrent = &snapshot.torrents[0];
            torrent.state == State::Downloading && torrent.downloaded == has
        })
        .await;
        scene.engine.close().await.unwrap();
        part.close().await.unwrap();

        let engine = open(&scene.state).await;
        wait_for_state(&engine, id, State::Downloading).await;
        assert_eq!(summary(&engine, id).downloaded, has);
        let seeder =
            start_seeder(&root.join("semeador"), &scene.torrent, &root.join("origem")).await;
        wait_for_state(&engine, id, State::Seeding).await;
        assert_eq!(
            hashes(&scene.destination.join("fotos-da-serra")),
            hashes(&scene.origin)
        );
        seeder.close().await.unwrap();
    });
}

/// A conferência completa troca o arquivo do mapa de pedaços; a retomada rápida usa o que está lá.
#[cfg(unix)]
#[test]
fn clean_close_reopens_without_a_full_check() {
    use std::os::unix::fs::MetadataExt;
    with_network(|| async {
        let scene = scenario().await;
        let id = scene.preview.id;
        copy_dir(&scene.origin, &scene.destination.join("fotos-da-serra"));
        let add_options = seedpace_core::AddOptions {
            use_existing: true,
            ..to_dir(&scene.destination)
        };
        scene.engine.add(id, add_options).await.unwrap();
        wait_for_state(&scene.engine, id, State::Seeding).await;
        let (piece_map, state) = (piece_map(&scene), scene.state.clone());
        scene.engine.close().await.unwrap();
        let before = std::fs::metadata(&piece_map).unwrap().ino();

        let engine = open(&state).await;
        wait_for_state(&engine, id, State::Seeding).await;
        assert_eq!(std::fs::metadata(&piece_map).unwrap().ino(), before);
        drop(engine);
    });
}

/// A cópia com o motor aberto é o disco como uma queda deixaria, com um trecho que não chegou a ser gravado.
#[test]
fn crash_with_a_lost_section_checks_everything_and_downloads_again() {
    with_network(|| async {
        let scene = scenario().await;
        let root = scene.destination.parent().unwrap();
        let id = scene.preview.id;
        let seeder =
            start_seeder(&root.join("semeador"), &scene.torrent, &root.join("origem")).await;
        scene
            .engine
            .add(id, to_dir(&scene.destination))
            .await
            .unwrap();
        wait_for_state(&scene.engine, id, State::Seeding).await;
        let copy = root.join("copia");
        copy_dir(&scene.state, &copy.join("estado"));
        copy_dir(&scene.destination, &copy.join("destino"));
        scene.engine.close().await.unwrap();
        seeder.close().await.unwrap();

        let (state, destination) = (copy.join("estado"), copy.join("destino"));
        replace_in_state(
            &state,
            scene.destination.to_str().unwrap(),
            destination.to_str().unwrap(),
        );
        let damaged = destination.join("fotos-da-serra/trilha.raw");
        let mut bytes = std::fs::read(&damaged).unwrap();
        bytes[40_000..].fill(0);
        std::fs::write(&damaged, bytes).unwrap();

        let engine = open(&state).await;
        assert!(checking(summary(&engine, id).state));
        wait_for_state(&engine, id, State::Downloading).await;
        let downloaded = summary(&engine, id).downloaded;
        assert!(
            downloaded > 0 && downloaded < scene.preview.total,
            "{downloaded}"
        );
        let seeder =
            start_seeder(&root.join("semeador"), &scene.torrent, &root.join("origem")).await;
        wait_for_state(&engine, id, State::Seeding).await;
        assert_eq!(
            hashes(&destination.join("fotos-da-serra")),
            hashes(&scene.origin)
        );
        seeder.close().await.unwrap();
    });
}

#[test]
fn verify_finds_what_was_damaged_on_disk() {
    with_network(|| async {
        let scene = scenario().await;
        let root = scene.destination.parent().unwrap();
        let id = scene.preview.id;
        let seeder =
            start_seeder(&root.join("semeador"), &scene.torrent, &root.join("origem")).await;
        scene
            .engine
            .add(id, to_dir(&scene.destination))
            .await
            .unwrap();
        wait_for_state(&scene.engine, id, State::Seeding).await;
        let damaged = scene.destination.join("fotos-da-serra/trilha.raw");
        std::fs::write(&damaged, vec![0; 90_000]).unwrap();

        scene.engine.verify(id).await.unwrap();
        assert!(checking(summary(&scene.engine, id).state));
        wait_for_state(&scene.engine, id, State::Seeding).await;
        assert_eq!(
            hashes(&scene.destination.join("fotos-da-serra")),
            hashes(&scene.origin)
        );
        seeder.close().await.unwrap();
    });
}

#[test]
fn verify_with_the_dir_missing_fails_and_resuming_recovers() {
    with_network(|| async {
        let scene = scenario().await;
        let root = scene.destination.parent().unwrap();
        let id = scene.preview.id;
        let seeder =
            start_seeder(&root.join("semeador"), &scene.torrent, &root.join("origem")).await;
        scene
            .engine
            .add(id, to_dir(&scene.destination))
            .await
            .unwrap();
        wait_for_state(&scene.engine, id, State::Seeding).await;
        seeder.close().await.unwrap();

        // O disco externo desligou, e depois só a pasta do torrent sumiu.
        let final_dir = scene.destination.join("fotos-da-serra");
        for missing in [&scene.destination, &final_dir] {
            let saved = root.join("guardada");
            move_dir(missing, &saved);
            let error = scene.engine.verify(id).await.unwrap_err();
            assert!(matches!(error, Error::Disk(_)), "{error}");
            assert_eq!(summary(&scene.engine, id).state, State::Failed);
            assert!(scene.engine.resume(id).await.is_err());
            assert!(!missing.exists(), "a pasta não é recriada vazia");
            move_dir(&saved, missing);
            scene.engine.resume(id).await.unwrap();
            wait_for_state(&scene.engine, id, State::Seeding).await;
        }
        assert_eq!(hashes(&final_dir), hashes(&scene.origin));
    });
}

/// Semeando o que já estava no destino. São 60 MB porque, com pouco, a amostra que a librqbit
/// confere pega quase tudo e esconde a falha.
async fn seeding_60_mb() -> Scenario {
    let scene = scenario_with(20_000_000).await;
    copy_dir(&scene.origin, &scene.destination.join("fotos-da-serra"));
    let add_options = confirming(&scene.destination);
    scene
        .engine
        .add(scene.preview.id, add_options)
        .await
        .unwrap();
    wait_for_state(&scene.engine, scene.preview.id, State::Seeding).await;
    scene
}

/// Zera 100 KB no meio: o trecho que não chegou ao disco.
fn damage(destination: &Path) {
    let damaged = destination.join("fotos-da-serra/trilha.raw");
    let mut bytes = std::fs::read(&damaged).unwrap();
    bytes[10_000_000..10_100_000].fill(0);
    std::fs::write(&damaged, bytes).unwrap();
}

/// Completo e fechado direito, abriu "com erro" sem a pasta, e ela voltou estragada.
async fn reopened_with_damaged_dir() -> Scenario {
    let mut scene = seeding_60_mb().await;
    scene.engine.close().await.unwrap();

    let saved = scene.destination.with_file_name("guardada");
    std::fs::rename(&scene.destination, &saved).unwrap();
    scene.engine = open(&scene.state).await;
    assert_eq!(
        summary(&scene.engine, scene.preview.id).state,
        State::Failed
    );
    std::fs::rename(&saved, &scene.destination).unwrap();
    damage(&scene.destination);
    scene
}

async fn found_the_damage(scene: &Scenario) {
    let id = scene.preview.id;
    wait_for(&scene.engine, id, "o fim da conferência", |snapshot| {
        matches!(
            snapshot.torrents[0].state,
            State::Seeding | State::Downloading
        )
    })
    .await;
    let checked = summary(&scene.engine, id);
    assert_eq!(checked.state, State::Downloading);
    assert!(checked.downloaded > 0 && checked.downloaded < scene.preview.total);
}

#[test]
fn verifying_one_that_opened_failed_checks_every_piece() {
    with_network(|| async {
        let scene = reopened_with_damaged_dir().await;
        scene.engine.verify(scene.preview.id).await.unwrap();
        found_the_damage(&scene).await;
    });
}

#[test]
fn resuming_one_that_opened_failed_checks_every_piece() {
    with_network(|| async {
        let scene = reopened_with_damaged_dir().await;
        scene.engine.resume(scene.preview.id).await.unwrap();
        found_the_damage(&scene).await;
    });
}

#[test]
fn reopening_after_a_failed_open_checks_every_piece() {
    with_network(|| async {
        let mut scene = reopened_with_damaged_dir().await;
        scene.engine.close().await.unwrap();
        scene.engine = open(&scene.state).await;
        found_the_damage(&scene).await;
    });
}

/// O disco externo saiu com o app aberto e só voltou depois de fechar.
#[test]
fn closing_without_the_dir_checks_every_piece_when_it_returns() {
    with_network(|| async {
        let mut scene = seeding_60_mb().await;
        let saved = scene.destination.with_file_name("guardada");
        move_dir(&scene.destination, &saved);
        scene.engine.close().await.unwrap();
        // Só este torrent paga a conferência: a marca dos outros continua limpa.
        assert!(session_is_clean(&scene.state));
        std::fs::rename(&saved, &scene.destination).unwrap();
        damage(&scene.destination);

        scene.engine = open(&scene.state).await;
        found_the_damage(&scene).await;
    });
}

#[cfg(unix)]
#[test]
fn closing_without_the_dir_and_unable_to_delete_the_map_leaves_the_mark_on() {
    use std::os::unix::fs::PermissionsExt;
    with_network(|| async {
        let scene = seeding_60_mb().await;
        let set_mode = |mode| {
            let permissions = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(scene.state.join("librqbit"), permissions).unwrap();
        };
        std::fs::rename(
            &scene.destination,
            scene.destination.with_file_name("guardada"),
        )
        .unwrap();
        set_mode(0o555);
        let closed = scene.engine.close().await;
        set_mode(0o755);
        closed.unwrap();
        assert!(!session_is_clean(&scene.state));
    });
}

#[test]
fn removing_one_that_opened_failed_leaves_no_trace_and_adding_again_checks_everything() {
    with_network(|| async {
        let scene = reopened_with_damaged_dir().await;
        let id = scene.preview.id;
        scene.engine.remove(id, false).await.unwrap();
        // O `.torrent` pode trazer a chave pessoal do tracker.
        for leftover in ["librqbit", "torrents"] {
            let left = hashes(&scene.state.join(leftover))
                .into_iter()
                .any(|(name, _)| name.to_string_lossy().contains(&id.to_string()));
            assert!(!left, "sobrou arquivo do torrent em {leftover}");
        }

        let torrent = Source::File(scene.torrent.clone());
        scene.engine.preview(torrent).await.unwrap();
        let add_options = confirming(&scene.destination);
        scene.engine.add(id, add_options).await.unwrap();
        found_the_damage(&scene).await;
    });
}

#[test]
fn reopening_with_the_dir_missing_neither_loses_the_torrent_nor_recreates_the_dir() {
    with_network(|| async {
        let scene = scenario().await;
        let id = scene.preview.id;
        scene
            .engine
            .add(id, to_dir(&scene.destination))
            .await
            .unwrap();
        wait_for_state(&scene.engine, id, State::Downloading).await;
        scene.engine.close().await.unwrap();
        let saved = scene.destination.with_file_name("guardada");
        std::fs::rename(&scene.destination, &saved).unwrap();

        let engine = open(&scene.state).await;
        assert_eq!(summary(&engine, id).state, State::Failed);
        let error = engine.remove(id, true).await;
        assert!(matches!(error, Err(Error::NotDeleted { .. })), "{error:?}");
        assert!(!scene.destination.exists());
        assert_eq!(hashes(&saved).len(), 3);
    });
}

/// Arquivo que cresceu com o app fechado passou a ser da pessoa: a librqbit o cortaria ao reabrir,
/// e "remover apagando" não pode levar o que o motor recusou.
#[test]
fn file_that_grew_while_closed_is_neither_truncated_nor_deleted() {
    with_network(|| async {
        let scene = scenario().await;
        let id = scene.preview.id;
        scene
            .engine
            .add(id, to_dir(&scene.destination))
            .await
            .unwrap();
        wait_for_state(&scene.engine, id, State::Downloading).await;
        scene.engine.close().await.unwrap();
        let final_dir = scene.destination.join("fotos-da-serra");
        let grown = final_dir.join("trilha.raw");
        std::fs::write(&grown, vec![7; 300_000]).unwrap();
        let before = sha256(&grown);

        let engine = open(&scene.state).await;
        assert_eq!(summary(&engine, id).state, State::Failed);
        assert_eq!(sha256(&grown), before);

        let error = engine.remove(id, true).await.unwrap_err();
        let Error::NotDeleted { remaining } = error else {
            panic!("{error}")
        };
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].0, grown);
        assert!(remaining[0].1.contains("maior"), "{}", remaining[0].1);
        assert_eq!(
            hashes(&final_dir),
            [(PathBuf::from("trilha.raw"), before)],
            "o resto era do torrent"
        );
        assert!(engine.snapshot().torrents.is_empty());
    });
}

#[test]
fn crash_between_forgetting_and_adding_adds_again() {
    with_network(|| async {
        let scene = scenario().await;
        let id = scene.preview.id;
        scene
            .engine
            .add(id, to_dir(&scene.destination))
            .await
            .unwrap();
        wait_for_state(&scene.engine, id, State::Downloading).await;
        scene.engine.close().await.unwrap();
        // No nosso estado, ausente na librqbit, com a marca ligada.
        std::fs::remove_dir_all(scene.state.join("librqbit")).unwrap();
        replace_in_state(
            &scene.state,
            "\"session_open\": false",
            "\"session_open\": true",
        );

        let engine = open(&scene.state).await;
        wait_for_state(&engine, id, State::Downloading).await;
        assert_eq!(engine.snapshot().torrents.len(), 1);
    });
}

#[test]
fn unreadable_state_uses_the_backup_and_without_it_adopts_from_librqbit_stopped() {
    with_network(|| async {
        let scene = scenario().await;
        let id = scene.preview.id;
        scene
            .engine
            .add(id, to_dir(&scene.destination))
            .await
            .unwrap();
        wait_for_state(&scene.engine, id, State::Downloading).await;
        scene.engine.close().await.unwrap();
        let (main_path, backup_path) = (
            scene.state.join("seedpace.json"),
            scene.state.join("seedpace.json.bak"),
        );

        std::fs::write(&main_path, "{").unwrap();
        let engine = open(&scene.state).await;
        wait_for_state(&engine, id, State::Downloading).await;
        engine.close().await.unwrap();
        let set_aside = scene.state.join("seedpace.json.corrupt");
        assert_eq!(std::fs::read(set_aside).unwrap(), b"{");

        std::fs::write(&main_path, "{").unwrap();
        std::fs::write(&backup_path, "").unwrap();
        let engine = open(&scene.state).await;
        wait_for_state(&engine, id, State::Stopped).await;
        let adopted = summary(&engine, id);
        assert_eq!(adopted.dir, scene.destination.join("fotos-da-serra"));
        engine.resume(id).await.unwrap();
        wait_for_state(&engine, id, State::Downloading).await;
    });
}

#[test]
fn lost_torrent_copy_is_rebuilt_or_asked_for_again() {
    with_network(|| async {
        let scene = scenario().await;
        let id = scene.preview.id;
        scene
            .engine
            .add(id, to_dir(&scene.destination))
            .await
            .unwrap();
        wait_for_state(&scene.engine, id, State::Downloading).await;
        scene.engine.close().await.unwrap();
        let ours = scene.state.join(format!("torrents/{id}.torrent"));
        let theirs = scene.state.join(format!("librqbit/{id}.torrent"));

        std::fs::remove_file(&ours).unwrap();
        let engine = open(&scene.state).await;
        wait_for_state(&engine, id, State::Downloading).await;
        assert!(ours.exists());
        engine.close().await.unwrap();

        std::fs::remove_file(&ours).unwrap();
        std::fs::remove_file(&theirs).unwrap();
        let engine = open(&scene.state).await;
        let lost = summary(&engine, id);
        assert_eq!(
            (lost.state, lost.name.as_str()),
            (State::Failed, "fotos-da-serra")
        );
        engine.preview(Source::File(scene.torrent)).await.unwrap();
        engine.add(id, to_dir(&scene.destination)).await.unwrap();
        wait_for_state(&engine, id, State::Downloading).await;
        assert_eq!(engine.snapshot().torrents.len(), 1);
    });
}

#[cfg(unix)]
#[test]
fn only_the_user_can_read_the_state_dir() {
    use std::os::unix::fs::PermissionsExt;
    with_network(|| async {
        let scene = scenario().await;
        let mode = std::fs::metadata(&scene.state)
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700);
    });
}
