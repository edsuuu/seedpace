//! Carga: fila com 20 torrents, limite medido em 10 s e ratio depois de 20 pausas.
//! São lentos e ficam fora da suíte rápida:
//! `cargo test -p seedpace-engine --locked --test load -- --ignored --nocapture`
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "test code")]

mod support;

use std::time::{Duration, Instant};

use seedpace_core::{Config, Network, Source, State, format};
use seedpace_engine::Engine;
use support::*;

const MIB: u64 = 1 << 20;

async fn update_config(engine: &Engine, change: impl FnOnce(&mut Config)) {
    let mut config = engine.snapshot().config.clone();
    change(&mut config);
    engine.configure(config).await.unwrap();
}

#[test]
#[ignore = "slow"]
fn twenty_torrents_with_a_queue_of_2_never_exceed_2_and_all_complete() {
    with_network(|| async {
        let temp = temp_dir();
        let root = temp.path();
        let (origin, destination) = (root.join("origin"), root.join("destination"));
        std::fs::create_dir(&destination).unwrap();
        let engine = open(&root.join("state")).await;
        update_config(&engine, |config| config.max_downloading = 2).await;
        let mut torrents = Vec::new();
        for n in 0..20 {
            let dir = generate_files(&origin, &format!("fotos-{n:02}"), 200_000);
            let torrent = root.join(format!("{n}.torrent"));
            make_torrent(&dir, &torrent).await;
            let source = Source::File(torrent.clone());
            let id = engine.preview(source).await.unwrap().id;
            engine.add(id, to_dir(&destination)).await.unwrap();
            torrents.push(torrent);
        }

        // Sem quem semeie: os dois primeiros ficam com as vagas.
        tokio::time::sleep(Duration::from_secs(3)).await;
        let states: Vec<_> = engine.snapshot().torrents.iter().map(|t| t.state).collect();
        assert_eq!(states[..2], [State::Downloading; 2], "{states:?}");
        assert_eq!(states[2..], [State::Queued; 18], "{states:?}");

        let seeder = Engine::open(&root.join("seeder"), Some(Network::local_only(SEEDER_PORT)))
            .await
            .unwrap();
        for torrent in &torrents {
            let id = seeder
                .preview(Source::File(torrent.clone()))
                .await
                .unwrap()
                .id;
            seeder.add(id, confirming(&origin)).await.unwrap();
        }

        let start = Instant::now();
        let mut snapshots = engine.subscribe();
        let mut peak = 0;
        loop {
            let snapshot = snapshots.borrow_and_update().clone();
            let count = |state| {
                snapshot
                    .torrents
                    .iter()
                    .filter(|t| t.state == state)
                    .count()
            };
            peak = peak.max(count(State::Downloading));
            if count(State::Seeding) == 20 {
                break;
            }
            let changed = tokio::time::timeout(DEADLINE, snapshots.changed()).await;
            assert!(
                changed.is_ok(),
                "the queue stalled: {:#?}",
                snapshot.torrents
            );
            assert!(start.elapsed() < 3 * DEADLINE);
        }
        println!(
            "20 torrents, queue of 2: {:?}, peak of {peak} downloading",
            start.elapsed()
        );
        assert!(peak <= 2, "{peak} downloading at the same time");
        assert_eq!(hashes(&destination), hashes(&origin));
        seeder.close().await.unwrap();
    });
}

/// Bytes por segundo de um contador durante 10 s, depois da cota que se junta no primeiro segundo.
async fn measure(counter: impl Fn() -> u64) -> u64 {
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let (start, before) = (Instant::now(), counter());
    tokio::time::sleep(Duration::from_secs(10)).await;
    ((counter() - before) as f64 / start.elapsed().as_secs_f64()) as u64
}

#[test]
#[ignore = "slow"]
fn limit_of_1_mib_measured_for_10_s_down_and_up() {
    with_network(|| async {
        let scene = scenario_with(14 << 20).await;
        let root = scene.destination.parent().unwrap();
        let (engine, id) = (&scene.engine, scene.preview.id);
        let seeder = start_seeder(&root.join("seeder"), &scene.torrent, &root.join("origin")).await;
        update_config(engine, |config| config.down_limit = Some(MIB as u32)).await;
        engine.add(id, to_dir(&scene.destination)).await.unwrap();
        wait_for(engine, id, "downloading", |r| {
            r.torrents[0].state == State::Downloading && r.torrents[0].downloaded > 0
        })
        .await;
        let down_rate = measure(|| summary(engine, id).downloaded).await;

        update_config(&seeder, |config| config.up_limit = Some(MIB as u32)).await;
        update_config(engine, |config| config.down_limit = None).await;
        let up_rate = measure(|| summary(&seeder, id).uploaded).await;
        assert_eq!(
            summary(engine, id).state,
            State::Downloading,
            "finished before the measurement"
        );

        println!(
            "limit of 1 MiB/s for 10 s: down {}, up {}",
            format::rate(down_rate),
            format::rate(up_rate)
        );
        let accepted = MIB / 2..=MIB * 12 / 10;
        assert!(accepted.contains(&down_rate), "down: {down_rate} B/s");
        assert!(accepted.contains(&up_rate), "up: {up_rate} B/s");
        seeder.close().await.unwrap();
    });
}

#[test]
#[ignore = "slow"]
fn ratio_never_drops_over_20_pauses_and_reopens_the_same() {
    const PAUSES: u64 = 20;
    with_network(|| async {
        let scene = scenario_with(20 << 20).await;
        let root = scene.destination.parent().unwrap();
        let (client, id) = (&scene.engine, scene.preview.id);
        let state = root.join("seeder");
        let seeder = start_seeder(&state, &scene.torrent, &root.join("origin")).await;
        // Devagar, para o download não acabar no meio das pausas.
        update_config(client, |config| config.down_limit = Some(MIB as u32)).await;
        client.add(id, to_dir(&scene.destination)).await.unwrap();

        let start = Instant::now();
        let mut uploaded = 0;
        for pause in 0..PAUSES {
            // Cada volta envia mais um tanto: pausa sem nada enviado não provaria a soma.
            wait_for(&seeder, id, &format!("uploading in round {pause}"), |r| {
                r.torrents[0].uploaded >= uploaded + 256 * 1024
            })
            .await;
            let before = summary(&seeder, id).uploaded;
            seeder.pause(id).await.unwrap();
            let stopped = summary(&seeder, id).uploaded;
            assert!(
                stopped >= before,
                "pause {pause}: {before} became {stopped}"
            );
            seeder.resume(id).await.unwrap();
            uploaded = summary(&seeder, id).uploaded;
            assert!(
                uploaded >= stopped,
                "resume {pause}: {stopped} became {uploaded}"
            );
        }
        client.pause(id).await.unwrap();
        let received = summary(client, id).downloaded;
        tokio::time::sleep(Duration::from_secs(1)).await;
        seeder.pause(id).await.unwrap();
        let last = summary(&seeder, id);
        // O que sai entre a leitura e a pausa não conta: alguns blocos de 16 KiB por vez.
        assert!(
            last.uploaded + PAUSES * 256 * 1024 >= received,
            "uploaded {} and the other side received {received}",
            last.uploaded
        );
        println!(
            "{PAUSES} pauses in {:?}: uploaded {}, received by the other side {received}, ratio {}",
            start.elapsed(),
            last.uploaded,
            format::ratio(last.uploaded, last.size)
        );

        seeder.close().await.unwrap();
        let network = Some(Network::local_only(SEEDER_PORT));
        let seeder = Engine::open(&state, network).await.unwrap();
        let reopened = summary(&seeder, id);
        assert_eq!(
            (reopened.uploaded, reopened.size),
            (last.uploaded, last.size)
        );
        seeder.close().await.unwrap();
    });
}
