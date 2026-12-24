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
async fn esperar_os_trackers(hostil: &TrackerHostil, perto: &UdpSocket, pedidos: usize) {
    let espera = async {
        let mut pacote = [0; 64];
        while hostil.pedidos.load(Ordering::Relaxed) <= pedidos
            || perto.recv_from(&mut pacote).is_err()
        {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::time::timeout(PRAZO, espera)
        .await
        .expect("os trackers de 127.0.0.1 não foram chamados");
    tokio::time::sleep(Duration::from_secs(2)).await;
}

#[test]
fn tracker_fora_de_127_0_0_1_nao_e_chamado() {
    com_rede(|| async {
        let fora = TcpListener::bind(("::1", PORTA_FORA)).unwrap();
        let fora_udp = UdpSocket::bind(("::1", PORTA_FORA)).unwrap();
        let perto = UdpSocket::bind(("127.0.0.1", PORTA_FORA)).unwrap();
        fora.set_nonblocking(true).unwrap();
        fora_udp.set_nonblocking(true).unwrap();
        perto.set_nonblocking(true).unwrap();
        let ninguem_saiu = |caso: &str| {
            assert!(fora.accept().is_err(), "{caso}: HTTP saiu de 127.0.0.1");
            let recebido = fora_udp.recv_from(&mut [0; 64]);
            assert!(recebido.is_err(), "{caso}: UDP saiu de 127.0.0.1");
        };

        let hostil = TrackerHostil::iniciar();
        let cena = cenario().await;
        let root = cena.destination.parent().unwrap();
        let trackers = vec![
            format!("http://[::1]:{PORTA_FORA}/announce"),
            format!("http://localhost:{PORTA_FORA}/announce"),
            format!("udp://[::1]:{PORTA_FORA}/announce"),
            format!("udp://localhost:{PORTA_FORA}/announce"),
            format!("udp://127.0.0.1:{PORTA_FORA}/announce"),
            TrackerHostil::url("desvio"),
        ];
        let bytes = seedpace_engine::criar(&cena.origem, trackers, Some(PEDACO))
            .await
            .unwrap();
        let torrent = root.join("de-fora.torrent");
        std::fs::write(&torrent, bytes).unwrap();
        let id = cena.motor.previa(Source::File(torrent)).await.unwrap().id;
        cena.motor
            .adicionar(id, em(&cena.destination))
            .await
            .unwrap();

        esperar_os_trackers(&hostil, &perto, 0).await;
        ninguem_saiu(".torrent");

        // A pessoa continua vendo e copiando os seis trackers: `--so-local` não muda o torrent.
        let detalhe = cena.motor.detalhe(id).await.unwrap();
        assert_eq!(detalhe.trackers, 6);

        cena.motor.remover(id, false).await.unwrap();
        let pedidos = hostil.pedidos.load(Ordering::Relaxed);
        cena.motor
            .adicionar_magnet(detalhe.magnet, em(&cena.destination))
            .await
            .unwrap();
        esperar_os_trackers(&hostil, &perto, pedidos).await;
        ninguem_saiu("magnet");
    });
}
