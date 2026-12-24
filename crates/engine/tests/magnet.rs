//! Magnet: a busca sobrevive a fechar, não depende de quem pediu e pode ser cancelada.
#![allow(clippy::unwrap_used, reason = "código de teste")]

mod support;

use seedpace_core::{AddOptions, Error, Id, Source, State};
use support::*;

fn magnet(id: Id) -> String {
    format!(
        "magnet:?xt=urn:btih:{id}&dn=fotos-da-serra&tr={}",
        Tracker::url()
    )
}

#[test]
fn without_a_request_the_fetch_survives_reopening_and_waits_for_the_choice() {
    with_network(|| async {
        let scene = scenario().await;
        let root = scene.destination.parent().unwrap();
        let id = scene.preview.id;
        // Quem pediu a prévia desiste: o diálogo fechou.
        let deadline = std::time::Duration::from_millis(300);
        let request = scene.engine.preview(Source::Magnet(magnet(id)));
        assert!(tokio::time::timeout(deadline, request).await.is_err());
        assert_eq!(summary(&scene.engine, id).state, State::FetchingMetadata);
        assert_eq!(summary(&scene.engine, id).name, "fotos-da-serra");
        scene.engine.close().await.unwrap();

        let engine = open(&scene.state).await;
        assert_eq!(summary(&engine, id).state, State::FetchingMetadata);
        assert!(engine.preview(Source::Pending(id)).await.is_err());
        let seeder =
            start_seeder(&root.join("semeador"), &scene.torrent, &root.join("origem")).await;
        wait_for_state(&engine, id, State::Stopped).await;
        assert!(summary(&engine, id).awaiting_choice);
        assert!(engine.resume(id).await.is_err(), "falta escolher a pasta");
        engine.close().await.unwrap();

        let engine = open(&scene.state).await;
        assert!(summary(&engine, id).awaiting_choice);
        assert!(hashes(&scene.destination).is_empty());
        let preview = engine.preview(Source::Pending(id)).await.unwrap();
        assert_eq!(preview, scene.preview);
        engine.add(id, to_dir(&scene.destination)).await.unwrap();
        wait_for_state(&engine, id, State::Seeding).await;
        assert!(!summary(&engine, id).awaiting_choice);
        assert_eq!(engine.snapshot().torrents.len(), 1);
        assert_eq!(
            hashes(&scene.destination.join("fotos-da-serra")),
            hashes(&scene.origin)
        );
        seeder.close().await.unwrap();
    });
}

#[test]
fn preview_returns_the_list_while_the_dialog_is_open() {
    with_network(|| async {
        let scene = scenario().await;
        let root = scene.destination.parent().unwrap();
        let seeder =
            start_seeder(&root.join("semeador"), &scene.torrent, &root.join("origem")).await;
        let preview = scene
            .engine
            .preview(Source::Magnet(magnet(scene.preview.id)))
            .await;
        assert_eq!(preview.unwrap(), scene.preview);
        seeder.close().await.unwrap();
    });
}

#[test]
fn saved_request_downloads_by_itself_after_reopening() {
    with_network(|| async {
        let scene = scenario().await;
        let root = scene.destination.parent().unwrap();
        let add_options = AddOptions {
            files: Some(vec![1]),
            ..to_dir(&scene.destination)
        };
        let id = scene
            .engine
            .add_magnet(magnet(scene.preview.id), add_options)
            .await
            .unwrap();
        assert_eq!(id, scene.preview.id);
        assert_eq!(summary(&scene.engine, id).state, State::FetchingMetadata);
        scene.engine.close().await.unwrap();

        let engine = open(&scene.state).await;
        let seeder =
            start_seeder(&root.join("semeador"), &scene.torrent, &root.join("origem")).await;
        wait_for_state(&engine, id, State::Seeding).await;
        let selected = &scene.preview.files[1];
        assert_eq!(summary(&engine, id).size, selected.size);
        assert_eq!(
            sha256(
                &scene
                    .destination
                    .join("fotos-da-serra")
                    .join(&selected.path)
            ),
            sha256(&scene.origin.join(&selected.path))
        );
        seeder.close().await.unwrap();
    });
}

#[test]
fn saved_request_rejected_by_the_destination_fails_and_accepts_another_dir() {
    with_network(|| async {
        let scene = scenario().await;
        let root = scene.destination.parent().unwrap();
        std::fs::create_dir(scene.destination.join("fotos-da-serra")).unwrap();
        std::fs::write(
            scene.destination.join("fotos-da-serra/trilha.raw"),
            "da pessoa",
        )
        .unwrap();
        let before = hashes(&scene.destination);
        let seeder =
            start_seeder(&root.join("semeador"), &scene.torrent, &root.join("origem")).await;

        let request = scene
            .engine
            .add_magnet(magnet(scene.preview.id), to_dir(&scene.destination));
        let id = request.await.unwrap();
        wait_for_state(&scene.engine, id, State::Failed).await;
        assert!(
            summary(&scene.engine, id)
                .error
                .unwrap()
                .contains("trilha.raw")
        );
        assert!(scene.engine.resume(id).await.is_err());
        assert_eq!(hashes(&scene.destination), before);

        let other = root.join("outra");
        std::fs::create_dir(&other).unwrap();
        scene.engine.add(id, to_dir(&other)).await.unwrap();
        wait_for_state(&scene.engine, id, State::Seeding).await;
        assert_eq!(hashes(&other.join("fotos-da-serra")), hashes(&scene.origin));
        assert_eq!(hashes(&scene.destination), before);
        seeder.close().await.unwrap();
    });
}

/// O magnet entrou antes, então ao reabrir ele vem antes do dono dos arquivos.
#[test]
fn magnet_rejected_for_an_owned_destination_stays_rejected_after_reopening() {
    with_network(|| async {
        let mut scene = scenario().await;
        let root = scene.destination.parent().unwrap().to_owned();
        let final_dir = scene.destination.join("fotos-da-serra");
        let other_origin = root.join("outra-origem/fotos-da-serra");
        for (index, file) in scene.preview.files.iter().enumerate() {
            let path = other_origin.join(&file.path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content(90 + index as u64, 150_000)).unwrap();
        }
        let other = root.join("outro.torrent");
        make_torrent(&other_origin, &other).await;
        let parsed = scene.engine.preview(Source::File(other.clone())).await;
        let intruder = magnet(parsed.unwrap().id);

        let id = scene.preview.id;
        let add_options = confirming(&scene.destination);
        let request = scene.engine.add_magnet(intruder, add_options.clone());
        let intruder = request.await.unwrap();
        copy_dir(&scene.origin, &final_dir);
        scene.engine.add(id, add_options).await.unwrap();
        wait_for_state(&scene.engine, id, State::Seeding).await;
        let seeder = start_seeder(&root.join("semeador"), &other, &root.join("outra-origem")).await;
        wait_for_state(&scene.engine, intruder, State::Failed).await;
        let reason = summary(&scene.engine, intruder).error;
        assert!(reason.as_ref().unwrap().contains(&id.to_string()));

        // Na segunda volta o dono perdeu as duas cópias do `.torrent`: só o nome e a pasta dizem o que é dele.
        for owner_state in [State::Seeding, State::Failed] {
            scene.engine.close().await.unwrap();
            if owner_state == State::Failed {
                for dir in ["torrents", "librqbit"] {
                    let copy = scene.state.join(dir).join(format!("{id}.torrent"));
                    std::fs::remove_file(copy).unwrap();
                }
            }
            scene.engine = open(&scene.state).await;
            wait_for_state(&scene.engine, id, owner_state).await;
            assert_eq!(summary(&scene.engine, intruder).state, State::Failed);
            if owner_state == State::Seeding {
                assert_eq!(
                    summary(&scene.engine, intruder).error,
                    reason,
                    "aponta o arquivo"
                );
            }
            assert!(scene.engine.resume(intruder).await.is_err());
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            assert_eq!(hashes(&final_dir), hashes(&scene.origin));
        }
        seeder.close().await.unwrap();
    });
}

#[test]
fn canceling_during_the_fetch_leaves_nothing() {
    with_network(|| async {
        let scene = scenario().await;
        let id = scene
            .engine
            .add_magnet(magnet(scene.preview.id), to_dir(&scene.destination))
            .await
            .unwrap();
        scene.engine.remove(id, true).await.unwrap();

        assert!(scene.engine.snapshot().torrents.is_empty());
        assert!(hashes(&scene.destination).is_empty());
        assert!(hashes(&scene.state.join("torrents")).is_empty());
        scene.engine.close().await.unwrap();
        assert!(open(&scene.state).await.snapshot().torrents.is_empty());
    });
}

#[test]
fn magnet_with_no_way_to_find_peers_or_with_a_bad_dir_is_rejected_at_once() {
    with_network(|| async {
        let scene = scenario().await;
        let no_tracker = format!("magnet:?xt=urn:btih:{}", scene.preview.id);
        let error = scene.engine.preview(Source::Magnet(no_tracker)).await;
        assert!(matches!(error, Err(Error::Engine(_))), "{error:?}");
        let missing = to_dir(&scene.destination.join("sumida"));
        let error = scene
            .engine
            .add_magnet(magnet(scene.preview.id), missing)
            .await;
        assert!(matches!(error, Err(Error::Disk(_))), "{error:?}");
        assert!(scene.engine.snapshot().torrents.is_empty());
    });
}
