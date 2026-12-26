//! O motor em regime: fila, limites, ratio, mapa de pedaços e tracker hostil.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "test code")]

mod support;

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use seedpace_core::{Config, Error, FileDetails, Id, Network, Source, State};
use seedpace_engine::Engine;
use support::*;

/// Cria os torrents na lista, na ordem, e devolve o `.torrent` de cada um. A origem fica em `<raiz>/origem`.
async fn fill_list(
    engine: &Engine,
    root: &Path,
    names: &[&str],
    bytes: usize,
) -> Vec<(Id, PathBuf)> {
    let destination = root.join("destination");
    std::fs::create_dir_all(&destination).unwrap();
    let mut list = Vec::new();
    for name in names {
        let origin = generate_files(&root.join("origin"), name, bytes);
        let torrent = root.join(format!("{name}.torrent"));
        make_torrent(&origin, &torrent).await;
        let source = Source::File(torrent.clone());
        let id = engine.preview(source).await.unwrap().id;
        engine.add(id, to_dir(&destination)).await.unwrap();
        list.push((id, torrent));
    }
    list
}

async fn update_config(engine: &Engine, change: impl FnOnce(&mut Config)) {
    let mut config = engine.snapshot().config.clone();
    change(&mut config);
    engine.configure(config).await.unwrap();
}

/// Espera a lista inteira ficar com estes estados, na ordem da fila.
async fn wait_for_queue(engine: &Engine, queue: &[(Id, State)]) {
    wait_for(engine, queue[0].0, &format!("{queue:?}"), |snapshot| {
        let now = snapshot
            .torrents
            .iter()
            .map(|torrent| (torrent.id, torrent.state));
        now.eq(queue.iter().copied())
    })
    .await;
}

/// Sem ninguém semeando, quem tem a vaga fica "baixando" até o teste mandar.
#[test]
fn queue_respects_the_maximum_the_order_and_the_users_pause() {
    use State::{Downloading, Queued, Seeding, Stopped};
    with_network(|| async {
        let temp = temp_dir();
        let root = temp.path();
        let state = root.join("state");
        let engine = open(&state).await;
        update_config(&engine, |config| config.max_downloading = 2).await;
        let names = ["one", "two", "three", "four"];
        let list = fill_list(&engine, root, &names, 100_000).await;
        let [one, two, three, four] = [0, 1, 2, 3].map(|position: usize| list[position].0);
        let queue = [
            (one, Downloading),
            (two, Downloading),
            (three, Queued),
            (four, Queued),
        ];
        wait_for_queue(&engine, &queue).await;

        engine.move_in_queue(four, 0).await.unwrap();
        let queue = [
            (four, Downloading),
            (one, Downloading),
            (two, Queued),
            (three, Queued),
        ];
        wait_for_queue(&engine, &queue).await;

        engine.pause(four).await.unwrap();
        let queue = [
            (four, Stopped),
            (one, Downloading),
            (two, Downloading),
            (three, Queued),
        ];
        wait_for_queue(&engine, &queue).await;

        // Um conclui e semeia fora das vagas; o próximo da ordem entra, e o pausado continua onde estava.
        let seeder = start_seeder(&root.join("seeder"), &list[0].1, &root.join("origin")).await;
        let queue = [
            (four, Stopped),
            (one, Seeding),
            (two, Downloading),
            (three, Downloading),
        ];
        wait_for_queue(&engine, &queue).await;

        engine.resume(four).await.unwrap();
        let queue = [
            (four, Downloading),
            (one, Seeding),
            (two, Downloading),
            (three, Queued),
        ];
        wait_for_queue(&engine, &queue).await;

        update_config(&engine, |config| config.max_downloading = 3).await;
        let queue = queue.map(|(id, state)| match state {
            Queued => (id, Downloading),
            _ => (id, state),
        });
        wait_for_queue(&engine, &queue).await;

        // Posição além do fim é o fim, e a ordem sobrevive a reabrir.
        engine.move_in_queue(four, 99).await.unwrap();
        engine.close().await.unwrap();
        let engine = open(&state).await;
        let queue = [
            (one, Seeding),
            (two, Downloading),
            (three, Downloading),
            (four, Downloading),
        ];
        wait_for_queue(&engine, &queue).await;
        seeder.close().await.unwrap();
    });
}

/// Retomar quem não tem vaga não derruba quem está baixando nem começa por um instante.
#[test]
fn resuming_without_a_slot_waits_in_the_queue() {
    with_network(|| async {
        let temp = temp_dir();
        let root = temp.path();
        let engine = open(&root.join("state")).await;
        update_config(&engine, |config| config.max_downloading = 1).await;
        let list = fill_list(&engine, root, &["one", "two"], 100_000).await;
        let [one, two] = [0, 1].map(|position: usize| list[position].0);
        wait_for_queue(&engine, &[(one, State::Downloading), (two, State::Queued)]).await;
        engine.pause(two).await.unwrap();
        assert_eq!(summary(&engine, two).state, State::Stopped);

        engine.resume(two).await.unwrap();

        assert_eq!(summary(&engine, two).state, State::Queued);
        assert_eq!(summary(&engine, one).state, State::Downloading);
    });
}

const MIB: u64 = 1 << 20;

/// Bytes por segundo durante 4 s, depois de gastar a cota que se junta no primeiro segundo.
async fn measure(engine: &Engine, id: Id) -> u64 {
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let (start, before) = (Instant::now(), summary(engine, id).downloaded);
    tokio::time::sleep(Duration::from_secs(4)).await;
    let downloaded = summary(engine, id).downloaded - before;
    assert_eq!(summary(engine, id).state, State::Downloading);
    (downloaded as f64 / start.elapsed().as_secs_f64()) as u64
}

#[test]
fn limits_change_while_the_download_runs() {
    with_network(|| async {
        let temp = temp_dir();
        let root = temp.path();
        let engine = open(&root.join("state")).await;
        update_config(&engine, |config| config.down_limit = Some(MIB as u32)).await;
        let list = fill_list(&engine, root, &["distribution"], 20 << 20).await;
        let (id, torrent) = &list[0];
        let seeder = start_seeder(&root.join("seeder"), torrent, &root.join("origin")).await;
        wait_for(&engine, *id, "downloading", |snapshot| {
            let torrent = &snapshot.torrents[0];
            torrent.state == State::Downloading && torrent.downloaded > 0
        })
        .await;
        let accepted = MIB / 2..MIB * 12 / 10;
        let down_rate = measure(&engine, *id).await;
        assert!(accepted.contains(&down_rate), "down: {down_rate} B/s");

        update_config(&seeder, |config| config.up_limit = Some(MIB as u32)).await;
        update_config(&engine, |config| config.down_limit = None).await;
        let up_rate = measure(&engine, *id).await;
        assert!(accepted.contains(&up_rate), "up: {up_rate} B/s");

        update_config(&seeder, |config| config.up_limit = None).await;
        let missing = summary(&engine, *id).size - summary(&engine, *id).downloaded;
        let start = Instant::now();
        let mut snapshots = engine.subscribe();
        while summary(&engine, *id).state != State::Seeding {
            assert_eq!(
                summary(&engine, *id).state,
                State::Downloading,
                "did not restart"
            );
            assert!(start.elapsed() < DEADLINE);
            snapshots.changed().await.unwrap();
        }
        let at_limit = Duration::from_secs(missing / MIB);
        assert!(
            start.elapsed() < at_limit / 3,
            "{missing} B in {:?}",
            start.elapsed()
        );
        seeder.close().await.unwrap();
    });
}

#[test]
fn uploaded_never_resets_and_the_ratio_target_still_holds() {
    with_network(|| async {
        let scene = scenario().await;
        let root = scene.destination.parent().unwrap();
        let (id, total) = (scene.preview.id, scene.preview.total);
        let state = root.join("seeder");
        let seeder = start_seeder(&state, &scene.torrent, &root.join("origin")).await;
        let has_uploaded = |minimum: u64| {
            move |snapshot: &seedpace_core::Snapshot| snapshot.torrents[0].uploaded >= minimum
        };
        scene
            .engine
            .add(id, to_dir(&scene.destination))
            .await
            .unwrap();
        wait_for(
            &seeder,
            id,
            "uploading everything once",
            has_uploaded(total),
        )
        .await;
        wait_for_state(&scene.engine, id, State::Seeding).await;
        scene.engine.close().await.unwrap();

        let mut before = summary(&seeder, id).uploaded;
        for _ in 0..2 {
            seeder.pause(id).await.unwrap();
            assert!(summary(&seeder, id).uploaded >= before);
            seeder.resume(id).await.unwrap();
            wait_for_state(&seeder, id, State::Seeding).await;
            assert!(summary(&seeder, id).uploaded >= before);
            before = summary(&seeder, id).uploaded;
        }

        // Quem baixa depois das pausas soma: o contador da librqbit sozinho pararia em 1 vez.
        let second = open(&root.join("second")).await;
        let preview = second.preview(Source::File(scene.torrent.clone())).await;
        let destination = root.join("second-destination");
        std::fs::create_dir(&destination).unwrap();
        let add_options = to_dir(&destination);
        second.add(preview.unwrap().id, add_options).await.unwrap();
        wait_for(
            &seeder,
            id,
            "uploading everything twice",
            has_uploaded(2 * total),
        )
        .await;
        wait_for_state(&second, id, State::Seeding).await;
        second.close().await.unwrap();

        update_config(&seeder, |config| config.ratio_target = Some(1.0)).await;
        wait_for_state(&seeder, id, State::Completed).await;
        let uploaded = summary(&seeder, id).uploaded;
        for _ in 0..10 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            assert_eq!(summary(&seeder, id).state, State::Completed);
        }
        seeder.close().await.unwrap();

        let network = Some(Network::local_only(SEEDER_PORT));
        let seeder = Engine::open(&state, network).await.unwrap();
        wait_for_state(&seeder, id, State::Completed).await;
        assert_eq!(summary(&seeder, id).uploaded, uploaded);

        // Subir o alvo devolve à semeadura; baixar de novo para outra vez.
        update_config(&seeder, |config| config.ratio_target = Some(50.0)).await;
        wait_for_state(&seeder, id, State::Seeding).await;
        update_config(&seeder, |config| config.ratio_target = Some(1.0)).await;
        wait_for_state(&seeder, id, State::Completed).await;

        seeder.resume(id).await.unwrap();
        wait_for_state(&seeder, id, State::Seeding).await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(summary(&seeder, id).state, State::Seeding);
        assert_eq!(summary(&seeder, id).uploaded, uploaded);
        seeder.close().await.unwrap();
    });
}

#[test]
fn bad_setting_is_rejected_and_good_one_survives_reopening() {
    with_network(|| async {
        let scene = scenario().await;
        let before = scene.engine.snapshot().config.clone();
        let bad_ones: [fn(&mut Config); 7] = [
            |config| config.max_downloading = 0,
            |config| config.down_limit = Some(0),
            |config| config.up_limit = Some(16_383),
            |config| config.ratio_target = Some(0.0),
            |config| config.ratio_target = Some(f32::NAN),
            |config| config.ratio_target = Some(f32::INFINITY),
            |config| config.default_dir = "does-not-exist".into(),
        ];
        for damage in bad_ones {
            let mut config = before.clone();
            damage(&mut config);
            let error = scene.engine.configure(config.clone()).await;
            assert!(error.is_err(), "{config:?}");
            assert_eq!(scene.engine.snapshot().config, before);
        }

        update_config(&scene.engine, |config| {
            config.max_downloading = 7;
            config.down_limit = Some(16_384);
            config.ratio_target = Some(1.5);
        })
        .await;
        let adjusted = scene.engine.snapshot().config.clone();
        assert_eq!(adjusted.max_downloading, 7, "the snapshot shows it at once");
        scene.engine.close().await.unwrap();

        // `--local-only` vale só naquela vez: salvar outro ajuste não pode desligar a DHT para sempre.
        let saved = std::fs::read_to_string(scene.state.join("seedpace.json")).unwrap();
        assert!(saved.contains("\"dht\": true"), "{saved}");
        let engine = open(&scene.state).await;
        assert_eq!(engine.snapshot().config, adjusted);

        // Trocada pela pessoa, a rede é gravada para a próxima abertura.
        update_config(&engine, |config| config.network.port = 4258).await;
        engine.close().await.unwrap();
        let saved = std::fs::read_to_string(scene.state.join("seedpace.json")).unwrap();
        assert!(saved.contains("\"port\": 4258"), "{saved}");
    });
}

#[test]
fn piece_bar_and_details_show_what_is_missing_and_where() {
    with_network(|| async {
        let scene = scenario_with(1 << 20).await;
        let root = scene.destination.parent().unwrap();
        let (engine, id) = (&scene.engine, scene.preview.id);
        let (part, _) = start_partial_seeder(root, &scene.torrent, &scene.origin).await;
        let index = |name: &str| {
            let mut files = scene.preview.files.iter();
            let file = files.find(|file| file.path.ends_with(name));
            file.unwrap().index
        };
        let mut add_options = to_dir(&scene.destination);
        // A parte tem a cachoeira e não tem a trilha.
        add_options.files = Some(vec![index("cachoeira.raw"), index("trilha.raw")]);
        engine.add(id, add_options).await.unwrap();
        wait_for(engine, id, "the waterfall file", |snapshot| {
            let torrent = &snapshot.torrents[0];
            torrent.state == State::Downloading && torrent.downloaded > MIB * 9 / 10
        })
        .await;
        part.close().await.unwrap();

        let torrent = summary(engine, id);
        assert_eq!(torrent.piece_bar.len(), 48);
        assert!(torrent.piece_bar.contains(&0) && torrent.piece_bar.contains(&255));

        let details = engine.details(id).await.unwrap();
        assert_eq!(details.piece_size, PIECE);
        let pieces = scene.preview.total.div_ceil(u64::from(PIECE));
        assert_eq!(u64::from(details.piece_count), pieces);
        assert_eq!(details.pieces.len() as u64, pieces, "one per piece");
        assert_eq!(details.trackers, 1);
        let details_of = |name: &str| -> &FileDetails {
            let mut files = details.files.iter();
            files.find(|file| file.path.ends_with(name)).unwrap()
        };
        let trail = details_of("trilha.raw");
        assert!(trail.downloaded < trail.size, "it is what the part lacks");
        let selected_files = details.files.iter().filter(|file| file.selected);
        assert_eq!(selected_files.count(), 2);

        // O magnet serve para outra pessoa: acha os metadados sozinho.
        let seeder = start_seeder(&root.join("seeder"), &scene.torrent, &root.join("origin")).await;
        let (state, network) = (root.join("other"), Some(Network::local_only(4253)));
        let other = Engine::open(&state, network).await.unwrap();
        let magnet = Source::Magnet(details.magnet.clone());
        assert_eq!(other.preview(magnet).await.unwrap(), scene.preview);
        seeder.close().await.unwrap();
    });
}

#[test]
fn details_exist_in_every_state() {
    with_network(|| async {
        let scene = scenario().await;
        let (engine, id) = (&scene.engine, scene.preview.id);
        let unknown = engine.details(id).await;
        assert_eq!(unknown, Err(Error::NotFound(id)));

        let magnet = format!("magnet:?xt=urn:btih:{id}&tr={}", Tracker::url());
        let add_options = to_dir(&scene.destination);
        engine
            .add_magnet(magnet.clone(), add_options)
            .await
            .unwrap();
        let details = engine.details(id).await.unwrap();
        assert!(details.files.is_empty() && details.pieces.is_empty());
        assert_eq!((details.magnet, details.trackers), (magnet, 1));
        engine.remove(id, false).await.unwrap();

        engine.preview(Source::File(scene.torrent)).await.unwrap();
        engine.add(id, to_dir(&scene.destination)).await.unwrap();
        wait_for_state(engine, id, State::Downloading).await;
        std::fs::remove_dir_all(scene.destination.join("fotos-da-serra")).unwrap();
        assert!(engine.verify(id).await.is_err());
        let details = engine.details(id).await.unwrap();
        assert_eq!(details.files.len(), 3);
        assert!(details.pieces.is_empty() && details.piece_count > 0);
        assert!(summary(engine, id).piece_bar.is_empty());
    });
}

#[test]
fn hostile_tracker_is_cut_off_and_the_torrent_completes_through_the_good_one() {
    with_network(|| async {
        let hostile = HostileTracker::start();
        let scene = scenario().await;
        let root = scene.destination.parent().unwrap();
        let torrent = root.join("with-hostile.torrent");
        let trackers = vec![
            HostileTracker::url("huge"),
            HostileTracker::url("endless"),
            Tracker::url(),
        ];
        let bytes = seedpace_engine::create(&scene.origin, trackers, Some(PIECE))
            .await
            .unwrap();
        std::fs::write(&torrent, bytes).unwrap();
        let seeder = start_seeder(&root.join("seeder"), &torrent, &root.join("origin")).await;
        let id = scene
            .engine
            .preview(Source::File(torrent))
            .await
            .unwrap()
            .id;
        scene
            .engine
            .add(id, to_dir(&scene.destination))
            .await
            .unwrap();
        wait_for_state(&scene.engine, id, State::Seeding).await;

        let (mut saw_huge, mut saw_endless) = (false, false);
        while !(saw_huge && saw_endless) {
            let attack = hostile.attacks.recv_timeout(Duration::from_secs(45));
            let attack = attack.expect("the endless tracker request was not cut off");
            if attack.huge {
                // O que passa de 1 MiB ficou nos buffers do sistema.
                assert!(attack.sent < 16 << 20, "{attack:?}");
                saw_huge = true;
            } else {
                assert!(attack.lasted > Duration::from_secs(25), "{attack:?}");
                saw_endless = true;
            }
        }
        seeder.close().await.unwrap();
    });
}
