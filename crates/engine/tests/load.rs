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

async fn mudar(motor: &Engine, mudanca: impl FnOnce(&mut Config)) {
    let mut config = motor.retrato().config.clone();
    mudanca(&mut config);
    motor.configurar(config).await.unwrap();
}

#[test]
#[ignore = "lento"]
fn vinte_torrents_com_fila_de_2_nunca_passam_de_2_e_todos_concluem() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let root = temporaria.path();
        let (origem, destination) = (root.join("origem"), root.join("destino"));
        std::fs::create_dir(&destination).unwrap();
        let motor = abrir(&root.join("estado")).await;
        mudar(&motor, |config| config.max_downloading = 2).await;
        let mut torrents = Vec::new();
        for n in 0..20 {
            let dir = gerar_arquivos(&origem, &format!("fotos-{n:02}"), 200_000);
            let torrent = root.join(format!("{n}.torrent"));
            criar_torrent(&dir, &torrent).await;
            let fonte = Source::File(torrent.clone());
            let id = motor.previa(fonte).await.unwrap().id;
            motor.adicionar(id, em(&destination)).await.unwrap();
            torrents.push(torrent);
        }

        // Sem quem semeie: os dois primeiros ficam com as vagas.
        tokio::time::sleep(Duration::from_secs(3)).await;
        let estados: Vec<_> = motor.retrato().torrents.iter().map(|t| t.state).collect();
        assert_eq!(estados[..2], [State::Downloading; 2], "{estados:?}");
        assert_eq!(estados[2..], [State::Queued; 18], "{estados:?}");

        let semeador = Engine::abrir(
            &root.join("semeador"),
            Some(Network::local_only(PORTA_SEMEADOR)),
        )
        .await
        .unwrap();
        for torrent in &torrents {
            let id = semeador
                .previa(Source::File(torrent.clone()))
                .await
                .unwrap()
                .id;
            semeador.adicionar(id, confirmando(&origem)).await.unwrap();
        }

        let comeco = Instant::now();
        let mut retratos = motor.assinar();
        let mut pico = 0;
        loop {
            let retrato = retratos.borrow_and_update().clone();
            let conta = |state| retrato.torrents.iter().filter(|t| t.state == state).count();
            pico = pico.max(conta(State::Downloading));
            if conta(State::Seeding) == 20 {
                break;
            }
            let mudou = tokio::time::timeout(PRAZO, retratos.changed()).await;
            assert!(mudou.is_ok(), "a fila parou: {:#?}", retrato.torrents);
            assert!(comeco.elapsed() < 3 * PRAZO);
        }
        println!(
            "20 torrents, fila de 2: {:?}, pico de {pico} baixando",
            comeco.elapsed()
        );
        assert!(pico <= 2, "{pico} baixando ao mesmo tempo");
        assert_eq!(hashes(&destination), hashes(&origem));
        semeador.fechar().await.unwrap();
    });
}

/// Bytes por segundo de um contador durante 10 s, depois da cota que se junta no primeiro segundo.
async fn medir(contador: impl Fn() -> u64) -> u64 {
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let (comeco, antes) = (Instant::now(), contador());
    tokio::time::sleep(Duration::from_secs(10)).await;
    ((contador() - antes) as f64 / comeco.elapsed().as_secs_f64()) as u64
}

#[test]
#[ignore = "lento"]
fn limite_de_1_mib_medido_em_10_s_na_descida_e_na_subida() {
    com_rede(|| async {
        let cena = cenario_de(14 << 20).await;
        let root = cena.destination.parent().unwrap();
        let (motor, id) = (&cena.motor, cena.previa.id);
        let semeador = semear(&root.join("semeador"), &cena.torrent, &root.join("origem")).await;
        mudar(motor, |config| config.down_limit = Some(MIB as u32)).await;
        motor.adicionar(id, em(&cena.destination)).await.unwrap();
        esperar(motor, id, "baixar", |r| {
            r.torrents[0].state == State::Downloading && r.torrents[0].downloaded > 0
        })
        .await;
        let down_rate = medir(|| resumo(motor, id).downloaded).await;

        mudar(&semeador, |config| config.up_limit = Some(MIB as u32)).await;
        mudar(motor, |config| config.down_limit = None).await;
        let up_rate = medir(|| resumo(&semeador, id).uploaded).await;
        assert_eq!(
            resumo(motor, id).state,
            State::Downloading,
            "acabou antes da medida"
        );

        println!(
            "limite de 1 MiB/s em 10 s: descida {}, subida {}",
            format::rate(down_rate),
            format::rate(up_rate)
        );
        let aceito = MIB / 2..=MIB * 12 / 10;
        assert!(aceito.contains(&down_rate), "descida: {down_rate} B/s");
        assert!(aceito.contains(&up_rate), "subida: {up_rate} B/s");
        semeador.fechar().await.unwrap();
    });
}

#[test]
#[ignore = "lento"]
fn ratio_nao_diminui_com_20_pausas_e_reabre_igual() {
    const PAUSAS: u64 = 20;
    com_rede(|| async {
        let cena = cenario_de(20 << 20).await;
        let root = cena.destination.parent().unwrap();
        let (cliente, id) = (&cena.motor, cena.previa.id);
        let state = root.join("semeador");
        let semeador = semear(&state, &cena.torrent, &root.join("origem")).await;
        // Devagar, para o download não acabar no meio das pausas.
        mudar(cliente, |config| config.down_limit = Some(MIB as u32)).await;
        cliente.adicionar(id, em(&cena.destination)).await.unwrap();

        let comeco = Instant::now();
        let mut uploaded = 0;
        for pausa in 0..PAUSAS {
            // Cada volta envia mais um tanto: pausa sem nada enviado não provaria a soma.
            esperar(&semeador, id, &format!("enviar na volta {pausa}"), |r| {
                r.torrents[0].uploaded >= uploaded + 256 * 1024
            })
            .await;
            let antes = resumo(&semeador, id).uploaded;
            semeador.pausar(id).await.unwrap();
            let stopped = resumo(&semeador, id).uploaded;
            assert!(stopped >= antes, "pausa {pausa}: {antes} virou {stopped}");
            semeador.retomar(id).await.unwrap();
            uploaded = resumo(&semeador, id).uploaded;
            assert!(
                uploaded >= stopped,
                "retomada {pausa}: {stopped} virou {uploaded}"
            );
        }
        cliente.pausar(id).await.unwrap();
        let recebido = resumo(cliente, id).downloaded;
        tokio::time::sleep(Duration::from_secs(1)).await;
        semeador.pausar(id).await.unwrap();
        let final_ = resumo(&semeador, id);
        // O que sai entre a leitura e a pausa não conta: alguns blocos de 16 KiB por vez.
        assert!(
            final_.uploaded + PAUSAS * 256 * 1024 >= recebido,
            "enviado {} e o outro recebeu {recebido}",
            final_.uploaded
        );
        println!(
            "{PAUSAS} pausas em {:?}: enviado {}, recebido pelo outro {recebido}, ratio {}",
            comeco.elapsed(),
            final_.uploaded,
            format::ratio(final_.uploaded, final_.size)
        );

        semeador.fechar().await.unwrap();
        let network = Some(Network::local_only(PORTA_SEMEADOR));
        let semeador = Engine::abrir(&state, network).await.unwrap();
        let reaberto = resumo(&semeador, id);
        assert_eq!(
            (reaberto.uploaded, reaberto.size),
            (final_.uploaded, final_.size)
        );
        semeador.fechar().await.unwrap();
    });
}
