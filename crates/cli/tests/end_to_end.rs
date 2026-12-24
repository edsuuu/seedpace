//! O fio inteiro pelo binário: criar o `.torrent`, baixar de um semeador local e comparar os arquivos.
#![allow(clippy::unwrap_used, reason = "código de teste")]

#[path = "../../engine/tests/support/mod.rs"]
mod support;

mod common;

use common::{seedpace, texto};
use support::*;

#[test]
fn cria_baixa_e_os_arquivos_sao_iguais() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let root = temporaria.path();
        let origem = gerar_arquivos(&root.join("origem"), "fotos-da-serra", 3 << 20);
        let (torrent, state, destination) = (
            root.join("fotos.torrent"),
            root.join("estado"),
            root.join("destino"),
        );
        std::fs::create_dir(&destination).unwrap();

        let criar = [
            "create",
            texto(&origem),
            "--tracker",
            &Tracker::url(),
            "-o",
            texto(&torrent),
        ];
        let saida = seedpace(&state, &criar);
        assert!(saida.status.success(), "{saida:?}");
        let de_novo = seedpace(&state, &criar);
        assert_eq!(
            de_novo.status.code(),
            Some(1),
            "não substitui o que já existe"
        );

        let semeador = semear(&root.join("semeador"), &torrent, &root.join("origem")).await;
        let baixar = [
            "download",
            texto(&torrent),
            "--dir",
            texto(&destination),
            "--exit-when-done",
        ];
        let saida = seedpace(&state, &baixar);

        assert!(saida.status.success(), "{saida:?}");
        assert!(
            String::from_utf8_lossy(&saida.stdout).contains("100%"),
            "{saida:?}"
        );
        assert_eq!(hashes(&destination.join("fotos-da-serra")), hashes(&origem));
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn so_baixa_os_arquivos_escolhidos() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let root = temporaria.path();
        let origem = gerar_arquivos(&root.join("origem"), "fotos-da-serra", 1 << 20);
        let (torrent, destination) = (root.join("fotos.torrent"), root.join("destino"));
        std::fs::create_dir(&destination).unwrap();
        criar_torrent(&origem, &torrent).await;
        let semeador = semear(&root.join("semeador"), &torrent, &root.join("origem")).await;
        let previa = semeador
            .previa(seedpace_core::Source::File(torrent.clone()))
            .await
            .unwrap();
        let selected = &previa.files[1];

        let index = selected.index.to_string();
        let argumentos = [
            "download",
            texto(&torrent),
            "--dir",
            texto(&destination),
            "--only",
            &index,
            "--exit-when-done",
        ];
        let saida = seedpace(&root.join("estado"), &argumentos);

        assert!(saida.status.success(), "{saida:?}");
        let baixados = hashes(&destination.join("fotos-da-serra"));
        let originais = hashes(&origem);
        for (path, hash) in &originais {
            let igual = baixados.contains(&(path.clone(), hash.clone()));
            assert_eq!(igual, *path == selected.path, "{}", path.display());
        }
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn erro_sai_com_1_e_uso_errado_com_2() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let state = temporaria.path().join("estado");
        let sumido = temporaria.path().join("sumido.torrent");
        let saida = seedpace(&state, &["download", texto(&sumido)]);
        assert_eq!(saida.status.code(), Some(1), "{saida:?}");
        assert!(
            String::from_utf8_lossy(&saida.stderr).contains("sumido.torrent"),
            "{saida:?}"
        );
        assert_eq!(seedpace(&state, &["download"]).status.code(), Some(2));
        let magnet = format!("magnet:?xt=urn:btih:{}", "0f".repeat(20));
        let saida = seedpace(&state, &["download", &magnet]);
        assert_eq!(saida.status.code(), Some(1), "{saida:?}");
        assert!(
            String::from_utf8_lossy(&saida.stderr).contains("não traz tracker"),
            "{saida:?}"
        );
    });
}
