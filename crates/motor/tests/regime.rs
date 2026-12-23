//! O motor em regime: fila, limites, ratio, mapa de pedaços e tracker hostil.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "código de teste")]

mod apoio;

use std::time::Duration;

use apoio::*;
use correnteza_nucleo::{Estado, Fonte};

#[test]
fn tracker_hostil_e_cortado_e_o_torrent_conclui_pelo_bom() {
    com_rede(|| async {
        let hostil = TrackerHostil::iniciar();
        let cena = cenario().await;
        let raiz = cena.destino.parent().unwrap();
        let torrent = raiz.join("com-hostil.torrent");
        let trackers = vec![
            TrackerHostil::url("gigante"),
            TrackerHostil::url("sem-fim"),
            Tracker::url(),
        ];
        let bytes = correnteza_motor::criar(&cena.origem, trackers, Some(PEDACO))
            .await
            .unwrap();
        std::fs::write(&torrent, bytes).unwrap();
        let semeador = semear(&raiz.join("semeador"), &torrent, &raiz.join("origem")).await;
        let id = cena.motor.previa(Fonte::Arquivo(torrent)).await.unwrap().id;
        cena.motor.adicionar(id, em(&cena.destino)).await.unwrap();
        esperar_estado(&cena.motor, id, Estado::Semeando).await;

        let (mut viu_gigante, mut viu_sem_fim) = (false, false);
        while !(viu_gigante && viu_sem_fim) {
            let ataque = hostil.ataques.recv_timeout(Duration::from_secs(45));
            let ataque = ataque.expect("o pedido ao tracker que nunca termina não foi cortado");
            if ataque.gigante {
                // O que passa de 1 MiB ficou nos buffers do sistema.
                assert!(ataque.enviados < 16 << 20, "{ataque:?}");
                viu_gigante = true;
            } else {
                assert!(ataque.durou > Duration::from_secs(25), "{ataque:?}");
                viu_sem_fim = true;
            }
        }
        semeador.fechar().await.unwrap();
    });
}
