//! Tracker hostil contra o binário `seedpace`, com a memória (RSS) do processo medida por `ps`.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "test code")]
#![cfg(unix)]

mod common;
#[path = "../../engine/tests/support/mod.rs"]
mod support;

use std::{
    process::Command,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use common::{Running, text};
use seedpace_core::State;
use support::*;

const CEILING_KIB: u64 = 64 << 10;

/// KiB residentes. Processo que morreu derruba o teste: `ps` não devolve número.
fn rss(pid: u32) -> u64 {
    let output = Command::new("ps")
        .args(["-o", "rss=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    text.trim().parse().expect("the process is gone")
}

/// Baixa pelo binário um torrent que aponta os trackers hostis das `routes` e o bom. Os hostis só
/// respondem depois da primeira medida; devolve quanto a memória cresceu, no pior momento, em KiB.
fn attack(routes: &[&str], lasting: Duration) -> u64 {
    let mut growth = 0;
    with_network(|| async {
        let hostile = HostileTracker::start();
        hostile.hold();
        let temp = temp_dir();
        let root = temp.path();
        let origin = generate_files(&root.join("origin"), "fotos-da-serra", 1 << 20);
        let (good, bad) = (root.join("good.torrent"), root.join("bad.torrent"));
        make_torrent(&origin, &good).await;
        let mut trackers: Vec<_> = routes
            .iter()
            .map(|route| HostileTracker::url(route))
            .collect();
        trackers.push(Tracker::url());
        let bytes = seedpace_engine::create(&origin, trackers, Some(PIECE))
            .await
            .unwrap();
        std::fs::write(&bad, bytes).unwrap();
        // Quem semeia só conhece o tracker bom: o info hash é o mesmo, e o ataque pega só o binário.
        let seeder = start_seeder(&root.join("seeder"), &good, &root.join("origin")).await;
        let destination = root.join("destination");
        std::fs::create_dir(&destination).unwrap();

        let arguments = ["download", text(&bad), "--dir", text(&destination)];
        let binary = Running::start(&root.join("state"), &arguments);
        let start = Instant::now();
        while hostile.requests.load(Ordering::Relaxed) < routes.len() {
            assert!(
                start.elapsed() < DEADLINE,
                "the binary did not ask the hostile trackers"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        let before = rss(binary.pid());
        hostile.release();

        let (start, mut peak) = (Instant::now(), before);
        while start.elapsed() < lasting {
            peak = peak.max(rss(binary.pid()));
            // Sem ler a saída o cano não enche o processo: o canal do teste não tem teto.
            std::thread::sleep(Duration::from_millis(100));
        }
        binary.wait_for_state(State::Seeding);
        assert_eq!(
            hashes(&destination.join("fotos-da-serra")),
            hashes(&origin),
            "the torrent did not complete through the good tracker"
        );
        println!(
            "{routes:?}: RSS before {} KiB, peak {peak} KiB in {lasting:?}",
            before
        );
        growth = peak - before;
        binary.interrupt();
        seeder.close().await.unwrap();
    });
    growth
}

#[test]
fn huge_junk_and_endless_responses_do_not_bloat_the_process() {
    // 35 s passam do prazo de 30 s do pedido que nunca termina.
    let growth = attack(&["huge", "junk", "endless"], Duration::from_secs(35));
    assert!(growth < CEILING_KIB, "grew {growth} KiB");
}

/// Cada resposta cabe no teto de 1 MiB, mas a soma delas não tinha teto: a librqbit guarda todo endereço.
#[test]
fn swarm_of_addresses_does_not_bloat_the_process() {
    let growth = attack(&["swarm"], Duration::from_secs(20));
    assert!(growth < CEILING_KIB, "grew {growth} KiB");
}
