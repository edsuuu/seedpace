//! Tracker hostil contra o binário `seedpace`, com a memória (RSS) do processo medida por `ps`.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "código de teste")]
#![cfg(unix)]

mod common;
#[path = "../../engine/tests/support/mod.rs"]
mod support;

use std::{
    process::Command,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use common::{Aberto, texto};
use seedpace_core::State;
use support::*;

const TETO_KIB: u64 = 64 << 10;

/// KiB residentes. Processo que morreu derruba o teste: `ps` não devolve número.
fn rss(pid: u32) -> u64 {
    let saida = Command::new("ps")
        .args(["-o", "rss=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    let texto = String::from_utf8(saida.stdout).unwrap();
    texto.trim().parse().expect("o processo sumiu")
}

/// Baixa pelo binário um torrent que aponta os trackers hostis das `rotas` e o bom. Os hostis só
/// respondem depois da primeira medida; devolve quanto a memória cresceu, no pior momento, em KiB.
fn atacar(rotas: &[&str], por: Duration) -> u64 {
    let mut crescimento = 0;
    com_rede(|| async {
        let hostil = TrackerHostil::iniciar();
        hostil.segurar();
        let temporaria = pasta_temporaria();
        let root = temporaria.path();
        let origem = gerar_arquivos(&root.join("origem"), "fotos-da-serra", 1 << 20);
        let (bom, ruim) = (root.join("bom.torrent"), root.join("ruim.torrent"));
        criar_torrent(&origem, &bom).await;
        let mut trackers: Vec<_> = rotas.iter().map(|rota| TrackerHostil::url(rota)).collect();
        trackers.push(Tracker::url());
        let bytes = seedpace_engine::criar(&origem, trackers, Some(PEDACO))
            .await
            .unwrap();
        std::fs::write(&ruim, bytes).unwrap();
        // Quem semeia só conhece o tracker bom: o info hash é o mesmo, e o ataque pega só o binário.
        let semeador = semear(&root.join("semeador"), &bom, &root.join("origem")).await;
        let destination = root.join("destino");
        std::fs::create_dir(&destination).unwrap();

        let argumentos = ["download", texto(&ruim), "--dir", texto(&destination)];
        let binario = Aberto::iniciar(&root.join("estado"), &argumentos);
        let comeco = Instant::now();
        while hostil.pedidos.load(Ordering::Relaxed) < rotas.len() {
            assert!(
                comeco.elapsed() < PRAZO,
                "o binário não perguntou aos hostis"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        let antes = rss(binario.pid());
        hostil.soltar();

        let (comeco, mut pico) = (Instant::now(), antes);
        while comeco.elapsed() < por {
            pico = pico.max(rss(binario.pid()));
            // Sem ler a saída o cano não enche o processo: o canal do teste não tem teto.
            std::thread::sleep(Duration::from_millis(100));
        }
        binario.esperar_estado(State::Seeding);
        assert_eq!(
            hashes(&destination.join("fotos-da-serra")),
            hashes(&origem),
            "o torrent não concluiu pelo tracker bom"
        );
        println!(
            "{rotas:?}: RSS antes {} KiB, pico {pico} KiB em {por:?}",
            antes
        );
        crescimento = pico - antes;
        binario.interromper();
        semeador.fechar().await.unwrap();
    });
    crescimento
}

#[test]
fn resposta_gigante_lixo_e_sem_fim_nao_incham_o_processo() {
    // 35 s passam do prazo de 30 s do pedido que nunca termina.
    let cresceu = atacar(&["gigante", "lixo", "sem-fim"], Duration::from_secs(35));
    assert!(cresceu < TETO_KIB, "cresceu {cresceu} KiB");
}

/// Cada resposta cabe no teto de 1 MiB, mas a soma delas não tinha teto: a librqbit guarda todo endereço.
#[test]
fn enxame_de_enderecos_nao_incha_o_processo() {
    let cresceu = atacar(&["enxame"], Duration::from_secs(20));
    assert!(cresceu < TETO_KIB, "cresceu {cresceu} KiB");
}
