//! Carga: fila com 20 torrents, limite medido em 10 s e ratio depois de 20 pausas.
//! São lentos e ficam fora da suíte rápida:
//! `cargo test -p seedpace-engine --locked --test load -- --ignored --nocapture`
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "código de teste")]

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
#[ignore = "lento"]
fn vinte_torrents_com_fila_de_2_nunca_passam_de_2_e_todos_concluem() {
    with_network(|| async {
        let temp = temp_dir();
        let root = temp.path();
        let (origin, destination) = (root.join("origem"), root.join("destino"));
        std::fs::create_dir(&destination).unwrap();
        let engine = open(&root.join("estado")).await;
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

        let seeder = Engine::open(
            &root.join("semeador"),
            Some(Network::local_only(SEEDER_PORT)),
        )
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
            assert!(changed.is_ok(), "a fila parou: {:#?}", snapshot.torrents);
            assert!(start.elapsed() < 3 * DEADLINE);
        }
        println!(
            "20 torrents, fila de 2: {:?}, pico de {peak} baixando",
            start.elapsed()
        );
        assert!(peak <= 2, "{peak} baixando ao mesmo tempo");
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
#[ignore = "lento"]
fn limite_de_1_mib_medido_em_10_s_na_descida_e_na_subida() {
    with_network(|| async {
        let scene = scenario_with(14 << 20).await;
        let root = scene.destination.parent().unwrap();
        let (engine, id) = (&scene.engine, scene.preview.id);
        let seeder =
            start_seeder(&root.join("semeador"), &scene.torrent, &root.join("origem")).await;
        update_config(engine, |config| config.down_limit = Some(MIB as u32)).await;
        engine.add(id, to_dir(&scene.destination)).await.unwrap();
        wait_for(engine, id, "baixar", |r| {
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
            "acabou antes da medida"
        );

        println!(
            "limite de 1 MiB/s em 10 s: descida {}, subida {}",
            format::rate(down_rate),
            format::rate(up_rate)
        );
        let accepted = MIB / 2..=MIB * 12 / 10;
        assert!(accepted.contains(&down_rate), "descida: {down_rate} B/s");
        assert!(accepted.contains(&up_rate), "subida: {up_rate} B/s");
        seeder.close().await.unwrap();
    });
}

#[test]
#[ignore = "lento"]
fn ratio_nao_diminui_com_20_pausas_e_reabre_igual() {
    const PAUSES: u64 = 20;
    with_network(|| async {
        let scene = scenario_with(20 << 20).await;
        let root = scene.destination.parent().unwrap();
        let (client, id) = (&scene.engine, scene.preview.id);
        let state = root.join("semeador");
        let seeder = start_seeder(&state, &scene.torrent, &root.join("origem")).await;
        // Devagar, para o download não acabar no meio das pausas.
        update_config(client, |config| config.down_limit = Some(MIB as u32)).await;
        client.add(id, to_dir(&scene.destination)).await.unwrap();

        let start = Instant::now();
        let mut uploaded = 0;
        for pause in 0..PAUSES {
            // Cada volta envia mais um tanto: pausa sem nada enviado não provaria a soma.
            wait_for(&seeder, id, &format!("enviar na volta {pause}"), |r| {
                r.torrents[0].uploaded >= uploaded + 256 * 1024
            })
            .await;
            let before = summary(&seeder, id).uploaded;
            seeder.pause(id).await.unwrap();
            let stopped = summary(&seeder, id).uploaded;
            assert!(stopped >= before, "pausa {pause}: {before} virou {stopped}");
            seeder.resume(id).await.unwrap();
            uploaded = summary(&seeder, id).uploaded;
            assert!(
                uploaded >= stopped,
                "retomada {pause}: {stopped} virou {uploaded}"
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
            "enviado {} e o outro recebeu {received}",
            last.uploaded
        );
        println!(
            "{PAUSES} pausas em {:?}: enviado {}, recebido pelo outro {received}, ratio {}",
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
