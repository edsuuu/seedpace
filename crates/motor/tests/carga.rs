//! Carga: fila com 20 torrents, limite medido em 10 s e ratio depois de 20 pausas.
//! São lentos e ficam fora da suíte rápida:
//! `cargo test -p correnteza-motor --locked --test carga -- --ignored --nocapture`
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "código de teste")]

mod apoio;

use std::time::{Duration, Instant};

use apoio::*;
use correnteza_motor::Motor;
use correnteza_nucleo::{Config, Estado, Fonte, Rede, formato};

const MIB: u64 = 1 << 20;

async fn mudar(motor: &Motor, mudanca: impl FnOnce(&mut Config)) {
    let mut config = motor.retrato().config.clone();
    mudanca(&mut config);
    motor.configurar(config).await.unwrap();
}

#[test]
#[ignore = "lento"]
fn vinte_torrents_com_fila_de_2_nunca_passam_de_2_e_todos_concluem() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let raiz = temporaria.path();
        let (origem, destino) = (raiz.join("origem"), raiz.join("destino"));
        std::fs::create_dir(&destino).unwrap();
        let motor = abrir(&raiz.join("estado")).await;
        mudar(&motor, |config| config.max_baixando = 2).await;
        let mut torrents = Vec::new();
        for n in 0..20 {
            let pasta = gerar_arquivos(&origem, &format!("fotos-{n:02}"), 200_000);
            let torrent = raiz.join(format!("{n}.torrent"));
            criar_torrent(&pasta, &torrent).await;
            let fonte = Fonte::Arquivo(torrent.clone());
            let id = motor.previa(fonte).await.unwrap().id;
            motor.adicionar(id, em(&destino)).await.unwrap();
            torrents.push(torrent);
        }

        // Sem quem semeie: os dois primeiros ficam com as vagas.
        tokio::time::sleep(Duration::from_secs(3)).await;
        let estados: Vec<_> = motor.retrato().torrents.iter().map(|t| t.estado).collect();
        assert_eq!(estados[..2], [Estado::Baixando; 2], "{estados:?}");
        assert_eq!(estados[2..], [Estado::NaFila; 18], "{estados:?}");

        let semeador = Motor::abrir(&raiz.join("semeador"), Some(Rede::so_local(PORTA_SEMEADOR)))
            .await
            .unwrap();
        for torrent in &torrents {
            let id = semeador
                .previa(Fonte::Arquivo(torrent.clone()))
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
            let conta = |estado| {
                retrato
                    .torrents
                    .iter()
                    .filter(|t| t.estado == estado)
                    .count()
            };
            pico = pico.max(conta(Estado::Baixando));
            if conta(Estado::Semeando) == 20 {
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
        assert_eq!(hashes(&destino), hashes(&origem));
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
        let raiz = cena.destino.parent().unwrap();
        let (motor, id) = (&cena.motor, cena.previa.id);
        let semeador = semear(&raiz.join("semeador"), &cena.torrent, &raiz.join("origem")).await;
        mudar(motor, |config| config.limite_descida = Some(MIB as u32)).await;
        motor.adicionar(id, em(&cena.destino)).await.unwrap();
        esperar(motor, id, "baixar", |r| {
            r.torrents[0].estado == Estado::Baixando && r.torrents[0].baixado > 0
        })
        .await;
        let descida = medir(|| resumo(motor, id).baixado).await;

        mudar(&semeador, |config| config.limite_subida = Some(MIB as u32)).await;
        mudar(motor, |config| config.limite_descida = None).await;
        let subida = medir(|| resumo(&semeador, id).enviado).await;
        assert_eq!(
            resumo(motor, id).estado,
            Estado::Baixando,
            "acabou antes da medida"
        );

        println!(
            "limite de 1 MiB/s em 10 s: descida {}, subida {}",
            formato::velocidade(descida),
            formato::velocidade(subida)
        );
        let aceito = MIB / 2..=MIB * 12 / 10;
        assert!(aceito.contains(&descida), "descida: {descida} B/s");
        assert!(aceito.contains(&subida), "subida: {subida} B/s");
        semeador.fechar().await.unwrap();
    });
}

#[test]
#[ignore = "lento"]
fn ratio_nao_diminui_com_20_pausas_e_reabre_igual() {
    const PAUSAS: u64 = 20;
    com_rede(|| async {
        let cena = cenario_de(20 << 20).await;
        let raiz = cena.destino.parent().unwrap();
        let (cliente, id) = (&cena.motor, cena.previa.id);
        let estado = raiz.join("semeador");
        let semeador = semear(&estado, &cena.torrent, &raiz.join("origem")).await;
        // Devagar, para o download não acabar no meio das pausas.
        mudar(cliente, |config| config.limite_descida = Some(MIB as u32)).await;
        cliente.adicionar(id, em(&cena.destino)).await.unwrap();

        let comeco = Instant::now();
        let mut enviado = 0;
        for pausa in 0..PAUSAS {
            // Cada volta envia mais um tanto: pausa sem nada enviado não provaria a soma.
            esperar(&semeador, id, &format!("enviar na volta {pausa}"), |r| {
                r.torrents[0].enviado >= enviado + 256 * 1024
            })
            .await;
            let antes = resumo(&semeador, id).enviado;
            semeador.pausar(id).await.unwrap();
            let parado = resumo(&semeador, id).enviado;
            assert!(parado >= antes, "pausa {pausa}: {antes} virou {parado}");
            semeador.retomar(id).await.unwrap();
            enviado = resumo(&semeador, id).enviado;
            assert!(
                enviado >= parado,
                "retomada {pausa}: {parado} virou {enviado}"
            );
        }
        cliente.pausar(id).await.unwrap();
        let recebido = resumo(cliente, id).baixado;
        tokio::time::sleep(Duration::from_secs(1)).await;
        semeador.pausar(id).await.unwrap();
        let final_ = resumo(&semeador, id);
        // O que sai entre a leitura e a pausa não conta: alguns blocos de 16 KiB por vez.
        assert!(
            final_.enviado + PAUSAS * 256 * 1024 >= recebido,
            "enviado {} e o outro recebeu {recebido}",
            final_.enviado
        );
        println!(
            "{PAUSAS} pausas em {:?}: enviado {}, recebido pelo outro {recebido}, ratio {}",
            comeco.elapsed(),
            final_.enviado,
            formato::ratio(final_.enviado, final_.tamanho)
        );

        semeador.fechar().await.unwrap();
        let rede = Some(Rede::so_local(PORTA_SEMEADOR));
        let semeador = Motor::abrir(&estado, rede).await.unwrap();
        let reaberto = resumo(&semeador, id);
        assert_eq!(
            (reaberto.enviado, reaberto.tamanho),
            (final_.enviado, final_.tamanho)
        );
        semeador.fechar().await.unwrap();
    });
}
