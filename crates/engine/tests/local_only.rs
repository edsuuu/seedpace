//! `--so-local` só fala com 127.0.0.1, mesmo que o `.torrent` ou o magnet citem outro lugar.
//! `[::1]` faz o papel de "fora": não é 127.0.0.1 e não sai desta máquina.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "código de teste")]

mod support;

use std::{
    net::{TcpListener, UdpSocket},
    sync::atomic::Ordering,
    time::Duration,
};

use seedpace_core::Source;
use support::*;

/// Espera o tracker do desvio, o de 127.0.0.1 em UDP e mais dois segundos para os outros.
async fn wait_for_trackers(hostile: &HostileTracker, near: &UdpSocket, requests: usize) {
    let wait = async {
        let mut packet = [0; 64];
        while hostile.requests.load(Ordering::Relaxed) <= requests
            || near.recv_from(&mut packet).is_err()
        {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::time::timeout(DEADLINE, wait)
        .await
        .expect("os trackers de 127.0.0.1 não foram chamados");
    tokio::time::sleep(Duration::from_secs(2)).await;
}

#[test]
fn tracker_fora_de_127_0_0_1_nao_e_chamado() {
    with_network(|| async {
        let outside = TcpListener::bind(("::1", OUTSIDE_PORT)).unwrap();
        let outside_udp = UdpSocket::bind(("::1", OUTSIDE_PORT)).unwrap();
        let near = UdpSocket::bind(("127.0.0.1", OUTSIDE_PORT)).unwrap();
        outside.set_nonblocking(true).unwrap();
        outside_udp.set_nonblocking(true).unwrap();
        near.set_nonblocking(true).unwrap();
        let nothing_left = |case: &str| {
            assert!(outside.accept().is_err(), "{case}: HTTP saiu de 127.0.0.1");
            let received = outside_udp.recv_from(&mut [0; 64]);
            assert!(received.is_err(), "{case}: UDP saiu de 127.0.0.1");
        };

        let hostile = HostileTracker::start();
        let scene = scenario().await;
        let root = scene.destination.parent().unwrap();
        let trackers = vec![
            format!("http://[::1]:{OUTSIDE_PORT}/announce"),
            format!("http://localhost:{OUTSIDE_PORT}/announce"),
            format!("udp://[::1]:{OUTSIDE_PORT}/announce"),
            format!("udp://localhost:{OUTSIDE_PORT}/announce"),
            format!("udp://127.0.0.1:{OUTSIDE_PORT}/announce"),
            HostileTracker::url("desvio"),
        ];
        let bytes = seedpace_engine::create(&scene.origin, trackers, Some(PIECE))
            .await
            .unwrap();
        let torrent = root.join("de-fora.torrent");
        std::fs::write(&torrent, bytes).unwrap();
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

        wait_for_trackers(&hostile, &near, 0).await;
        nothing_left(".torrent");

        // A pessoa continua vendo e copiando os seis trackers: `--so-local` não muda o torrent.
        let details = scene.engine.details(id).await.unwrap();
        assert_eq!(details.trackers, 6);

        scene.engine.remove(id, false).await.unwrap();
        let requests = hostile.requests.load(Ordering::Relaxed);
        scene
            .engine
            .add_magnet(details.magnet, to_dir(&scene.destination))
            .await
            .unwrap();
        wait_for_trackers(&hostile, &near, requests).await;
        nothing_left("magnet");
    });
}
