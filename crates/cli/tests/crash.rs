//! `kill -9` no binário e `rodar` depois: nada de arquivo errado nem pedido esquecido.
#![allow(clippy::unwrap_used, reason = "código de teste")]
#![cfg(unix)]

mod common;
#[path = "../../engine/tests/support/mod.rs"]
mod support;

use common::{Aberto, certo, texto};
use seedpace_core::{Config, Estado, Previa};
use seedpace_engine::Motor;
use support::*;

const BYTES: usize = 3 << 20;

/// Semeador a 2 MiB/s, para dar tempo de matar o cliente no meio.
async fn semear_devagar(raiz: &std::path::Path, torrent: &std::path::Path) -> Motor {
    let semeador = semear(&raiz.join("semeador"), torrent, &raiz.join("origem")).await;
    let config = semeador.retrato().config.clone();
    semeador
        .configurar(Config {
            limite_subida: Some(2 << 20),
            ..config
        })
        .await
        .unwrap();
    semeador
}

/// Mata no meio do download e, se pedido, zera um trecho já baixado antes de `rodar`.
fn derrubar_e_retomar(zerar: bool) {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let raiz = temporaria.path();
        let origem = gerar_arquivos(&raiz.join("origem"), "fotos-da-serra", BYTES);
        let torrent = raiz.join("fotos.torrent");
        criar_torrent(&origem, &torrent).await;
        let (estado, destino) = (raiz.join("estado"), raiz.join("destino"));
        std::fs::create_dir(&destino).unwrap();
        let semeador = semear_devagar(raiz, &torrent).await;

        let baixar = ["baixar", texto(&torrent), "--pasta", texto(&destino)];
        let rodando = Aberto::iniciar(&estado, &baixar);
        // Na conferência, `baixado` são os bytes conferidos: sem o estado, a espera aceita antes de baixar.
        let meio = rodando.esperar("metade", |t| {
            t.estado == Estado::Baixando && t.baixado * 2 >= t.tamanho
        });
        rodando.matar();
        assert!(meio.baixado < meio.tamanho, "morreu no meio: {meio:?}");

        if zerar {
            let arquivo = destino.join("fotos-da-serra/cachoeira.raw");
            let mut bytes = std::fs::read(&arquivo).unwrap();
            let original = std::fs::read(origem.join("cachoeira.raw")).unwrap();
            let trecho = 100_000..400_000;
            assert_eq!(
                bytes[trecho.clone()],
                original[trecho.clone()],
                "já tinha chegado"
            );
            bytes[trecho].fill(0);
            std::fs::write(&arquivo, bytes).unwrap();
        }

        let rodando = Aberto::iniciar(&estado, &["rodar"]);
        assert_eq!(rodando.proximo().torrents[0].estado, Estado::Verificando);
        rodando.esperar_estado(Estado::Semeando);
        rodando.interromper();
        assert_eq!(hashes(&destino.join("fotos-da-serra")), hashes(&origem));
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn morto_no_meio_verifica_e_conclui() {
    derrubar_e_retomar(false);
}

#[test]
fn morto_no_meio_com_trecho_zerado_baixa_o_trecho_de_novo() {
    derrubar_e_retomar(true);
}

#[test]
fn magnet_morto_antes_dos_metadados_guarda_a_pasta_e_os_arquivos() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let raiz = temporaria.path();
        let origem = gerar_arquivos(&raiz.join("origem"), "fotos-da-serra", 1 << 20);
        let torrent = raiz.join("fotos.torrent");
        criar_torrent(&origem, &torrent).await;
        let (estado, destino) = (raiz.join("estado"), raiz.join("destino"));
        std::fs::create_dir(&destino).unwrap();
        let previa: Previa =
            serde_json::from_str(&certo(&estado, &["arquivos", texto(&torrent), "--json"]))
                .unwrap();
        let escolhido = &previa.arquivos[1];
        let magnet = format!("magnet:?xt=urn:btih:{}&tr={}", previa.id, Tracker::url());

        let so = escolhido.indice.to_string();
        let baixar = ["baixar", &magnet, "--pasta", texto(&destino), "--so", &so];
        let rodando = Aberto::iniciar(&estado, &baixar);
        rodando.esperar_estado(Estado::BuscandoMetadados);
        rodando.matar();
        assert!(hashes(&destino).is_empty());

        let semeador = semear(&raiz.join("semeador"), &torrent, &raiz.join("origem")).await;
        let rodando = Aberto::iniciar(&estado, &["rodar"]);
        rodando.esperar_estado(Estado::Semeando);
        rodando.interromper();

        let baixados = hashes(&destino.join("fotos-da-serra"));
        for (caminho, hash) in hashes(&origem) {
            assert_eq!(
                baixados.contains(&(caminho.clone(), hash)),
                caminho == escolhido.caminho,
                "{}",
                caminho.display()
            );
        }
        // O `arquivos` de um magnet que não estava na lista não o deixa lá.
        certo(&estado, &["remover", &previa.id.to_string()]);
        let saida = certo(&estado, &["arquivos", &magnet]);
        assert!(saida.contains("mirante.raw"), "{saida}");
        assert!(certo(&estado, &["lista"]).contains("nenhum torrent"));
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn magnet_parado_sai_sem_esperar_os_metadados_e_continua_parado_quando_eles_chegam() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let raiz = temporaria.path();
        let origem = gerar_arquivos(&raiz.join("origem"), "fotos-da-serra", 1 << 20);
        let torrent = raiz.join("fotos.torrent");
        criar_torrent(&origem, &torrent).await;
        let (estado, destino) = (raiz.join("estado"), raiz.join("destino"));
        std::fs::create_dir(&destino).unwrap();
        let previa: Previa =
            serde_json::from_str(&certo(&estado, &["arquivos", texto(&torrent), "--json"]))
                .unwrap();
        let magnet = format!("magnet:?xt=urn:btih:{}&tr={}", previa.id, Tracker::url());

        // Sem semeador, os metadados não chegam: `certo` reprova se o comando ficar esperando.
        let baixar = ["baixar", &magnet, "--parado", "--pasta", texto(&destino)];
        certo(&estado, &baixar);
        assert!(certo(&estado, &["lista"]).contains(&previa.id.to_string()[..8]));

        let semeador = semear(&raiz.join("semeador"), &torrent, &raiz.join("origem")).await;
        let rodando = Aberto::iniciar(&estado, &["rodar"]);
        let parado = rodando.esperar_estado(Estado::Parado);
        rodando.interromper();
        assert!(
            !parado.aguarda_escolha,
            "o pedido guardado vale: {parado:?}"
        );
        // A librqbit cria os arquivos já no registro, ainda sem conteúdo.
        assert_eq!(parado.baixado, 0, "parado não baixa");
        let no_disco = hashes(&destino.join("fotos-da-serra"));
        assert!(
            hashes(&origem)
                .iter()
                .all(|arquivo| !no_disco.contains(arquivo))
        );
        semeador.fechar().await.unwrap();
    });
}
