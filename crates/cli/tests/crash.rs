//! `kill -9` no binário e `run` depois: nada de arquivo errado nem pedido esquecido.
#![allow(clippy::unwrap_used, reason = "código de teste")]
#![cfg(unix)]

mod common;
#[path = "../../engine/tests/support/mod.rs"]
mod support;

use common::{Aberto, certo, texto};
use seedpace_core::{Config, Preview, State};
use seedpace_engine::Engine;
use support::*;

const BYTES: usize = 3 << 20;

/// Semeador a 2 MiB/s, para dar tempo de matar o cliente no meio.
async fn semear_devagar(root: &std::path::Path, torrent: &std::path::Path) -> Engine {
    let semeador = semear(&root.join("semeador"), torrent, &root.join("origem")).await;
    let config = semeador.retrato().config.clone();
    semeador
        .configurar(Config {
            up_limit: Some(2 << 20),
            ..config
        })
        .await
        .unwrap();
    semeador
}

/// Mata no meio do download e, se pedido, zera um trecho já baixado antes de `run`.
fn derrubar_e_retomar(zerar: bool) {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let root = temporaria.path();
        let origem = gerar_arquivos(&root.join("origem"), "fotos-da-serra", BYTES);
        let torrent = root.join("fotos.torrent");
        criar_torrent(&origem, &torrent).await;
        let (state, destination) = (root.join("estado"), root.join("destino"));
        std::fs::create_dir(&destination).unwrap();
        let semeador = semear_devagar(root, &torrent).await;

        let baixar = ["download", texto(&torrent), "--dir", texto(&destination)];
        let rodando = Aberto::iniciar(&state, &baixar);
        // Na conferência, `downloaded` são os bytes conferidos: sem o estado, a espera aceita antes de baixar.
        let meio = rodando.esperar("metade", |t| {
            t.state == State::Downloading && t.downloaded * 2 >= t.size
        });
        rodando.matar();
        assert!(meio.downloaded < meio.size, "morreu no meio: {meio:?}");

        if zerar {
            let arquivo = destination.join("fotos-da-serra/cachoeira.raw");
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

        let rodando = Aberto::iniciar(&state, &["run"]);
        assert_eq!(rodando.proximo().torrents[0].state, State::Verifying);
        rodando.esperar_estado(State::Seeding);
        rodando.interromper();
        assert_eq!(hashes(&destination.join("fotos-da-serra")), hashes(&origem));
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
        let root = temporaria.path();
        let origem = gerar_arquivos(&root.join("origem"), "fotos-da-serra", 1 << 20);
        let torrent = root.join("fotos.torrent");
        criar_torrent(&origem, &torrent).await;
        let (state, destination) = (root.join("estado"), root.join("destino"));
        std::fs::create_dir(&destination).unwrap();
        let previa: Preview =
            serde_json::from_str(&certo(&state, &["files", texto(&torrent), "--json"])).unwrap();
        let selected = &previa.files[1];
        let magnet = format!("magnet:?xt=urn:btih:{}&tr={}", previa.id, Tracker::url());

        let so = selected.index.to_string();
        let baixar = [
            "download",
            &magnet,
            "--dir",
            texto(&destination),
            "--only",
            &so,
        ];
        let rodando = Aberto::iniciar(&state, &baixar);
        rodando.esperar_estado(State::FetchingMetadata);
        rodando.matar();
        assert!(hashes(&destination).is_empty());

        let semeador = semear(&root.join("semeador"), &torrent, &root.join("origem")).await;
        let rodando = Aberto::iniciar(&state, &["run"]);
        rodando.esperar_estado(State::Seeding);
        rodando.interromper();

        let baixados = hashes(&destination.join("fotos-da-serra"));
        for (path, hash) in hashes(&origem) {
            assert_eq!(
                baixados.contains(&(path.clone(), hash)),
                path == selected.path,
                "{}",
                path.display()
            );
        }
        // O `files` de um magnet que não estava na lista não o deixa lá.
        certo(&state, &["remove", &previa.id.to_string()]);
        let saida = certo(&state, &["files", &magnet]);
        assert!(saida.contains("mirante.raw"), "{saida}");
        assert!(certo(&state, &["list"]).contains("nenhum torrent"));
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn magnet_parado_sai_sem_esperar_os_metadados_e_continua_parado_quando_eles_chegam() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let root = temporaria.path();
        let origem = gerar_arquivos(&root.join("origem"), "fotos-da-serra", 1 << 20);
        let torrent = root.join("fotos.torrent");
        criar_torrent(&origem, &torrent).await;
        let (state, destination) = (root.join("estado"), root.join("destino"));
        std::fs::create_dir(&destination).unwrap();
        let previa: Preview =
            serde_json::from_str(&certo(&state, &["files", texto(&torrent), "--json"])).unwrap();
        let magnet = format!("magnet:?xt=urn:btih:{}&tr={}", previa.id, Tracker::url());

        // Sem semeador, os metadados não chegam: `certo` reprova se o comando ficar esperando.
        let baixar = [
            "download",
            &magnet,
            "--stopped",
            "--dir",
            texto(&destination),
        ];
        certo(&state, &baixar);
        assert!(certo(&state, &["list"]).contains(&previa.id.to_string()[..8]));

        let semeador = semear(&root.join("semeador"), &torrent, &root.join("origem")).await;
        let rodando = Aberto::iniciar(&state, &["run"]);
        let stopped = rodando.esperar_estado(State::Stopped);
        rodando.interromper();
        assert!(
            !stopped.awaiting_choice,
            "o pedido guardado vale: {stopped:?}"
        );
        // A librqbit cria os arquivos já no registro, ainda sem conteúdo.
        assert_eq!(stopped.downloaded, 0, "parado não baixa");
        let no_disco = hashes(&destination.join("fotos-da-serra"));
        assert!(
            hashes(&origem)
                .iter()
                .all(|arquivo| !no_disco.contains(arquivo))
        );
        semeador.fechar().await.unwrap();
    });
}
