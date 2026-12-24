//! Cada comando pelo binário: saída, código de retorno e o que fica no disco.
#![allow(clippy::unwrap_used, reason = "código de teste")]
#![cfg(unix)]

mod common;
#[path = "../../engine/tests/support/mod.rs"]
mod support;

use std::{
    fs::{Permissions, set_permissions},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use common::{Aberto, certo, recusado, seedpace, texto};
use seedpace_core::{Preview, Snapshot, State};
use support::*;

/// Um `.torrent` de três arquivos e uma pasta de destino vazia, sem motor aberto neste processo.
struct Cena {
    temporaria: tempfile::TempDir,
    state: PathBuf,
    torrent: PathBuf,
    origem: PathBuf,
    destination: PathBuf,
}

impl Cena {
    async fn new(name: &str, bytes_por_arquivo: usize) -> Self {
        let temporaria = pasta_temporaria();
        let root = temporaria.path();
        let origem = gerar_arquivos(&root.join("origem"), name, bytes_por_arquivo);
        let torrent = root.join(format!("{name}.torrent"));
        criar_torrent(&origem, &torrent).await;
        let destination = root.join("destino");
        std::fs::create_dir(&destination).unwrap();
        Self {
            state: root.join("estado"),
            temporaria,
            torrent,
            origem,
            destination,
        }
    }

    fn root(&self) -> &Path {
        self.temporaria.path()
    }

    fn previa(&self, torrent: &Path) -> Preview {
        serde_json::from_str(&certo(&self.state, &["files", texto(torrent), "--json"])).unwrap()
    }

    fn lista(&self) -> Snapshot {
        serde_json::from_str(&certo(&self.state, &["list", "--json"])).unwrap()
    }
}

fn index(previa: &Preview, name: &str) -> String {
    let arquivo = previa
        .files
        .iter()
        .find(|arquivo| arquivo.path.ends_with(name));
    arquivo.unwrap().index.to_string()
}

#[test]
fn arquivos_e_lista_nao_abrem_o_motor_nem_mudam_nada() {
    com_rede(|| async {
        let cena = Cena::new("fotos-da-serra", 100_000).await;

        assert!(certo(&cena.state, &["list"]).contains("nenhum torrent"));
        assert_eq!(certo(&cena.state, &["list", "--json"]), "");
        let saida = certo(&cena.state, &["files", texto(&cena.torrent)]);
        assert!(saida.contains("mirante.raw"), "{saida}");
        assert_eq!(cena.previa(&cena.torrent).files.len(), 3);
        assert!(!cena.state.exists(), "nada foi criado");
    });
}

#[test]
fn muda_e_grava_e_a_segunda_instancia_sai_com_3() {
    com_rede(|| async {
        let cena = Cena::new("fotos-da-serra", 100_000).await;
        let outra = Cena::new("disco-ao-vivo-flac", 50_000).await;
        let state = &cena.state;
        for torrent in [&cena.torrent, &outra.torrent] {
            let argumentos = [
                "download",
                texto(torrent),
                "--dir",
                texto(&cena.destination),
                "--stopped",
            ];
            certo(state, &argumentos);
        }
        let (um, dois) = (cena.previa(&cena.torrent), cena.previa(&outra.torrent));
        let prefixo = &um.id.to_string()[..8];
        assert_eq!(cena.lista().torrents.len(), 2);
        assert_eq!(cena.lista().torrents[0].state, State::Stopped);

        for comando in ["pause", "resume", "verify", "remove"] {
            let error = recusado(state, &[comando, "ffffffffffff"]);
            assert!(error.contains("ffffffffffff"), "{error}");
        }
        assert!(recusado(state, &["queue", "nao-e-hash", "1"]).contains("nao-e-hash"));
        assert!(recusado(state, &["pause", ""]).contains("lista"));
        assert_eq!(
            seedpace(state, &["queue", prefixo, "0"]).status.code(),
            Some(2)
        );

        certo(state, &["queue", &dois.id.to_string(), "1"]);
        assert_eq!(cena.lista().torrents[0].id, dois.id);
        certo(state, &["resume", prefixo]);
        assert_ne!(cena.lista().torrents[1].state, State::Stopped);
        certo(state, &["pause", prefixo]);
        assert_eq!(cena.lista().torrents[1].state, State::Stopped);
        certo(state, &["verify", prefixo]);

        certo(state, &["limit", "--down", "2M", "--up", "500K"]);
        let limites = cena.lista().config;
        assert_eq!(limites.down_limit, Some(2 << 20));
        assert_eq!(limites.up_limit, Some(500 << 10));
        certo(state, &["limit", "--up", "0"]);
        assert!(certo(state, &["limit"]).contains("sem limite"));
        assert_eq!(cena.lista().config.down_limit, Some(2 << 20));
        assert!(recusado(state, &["limit", "--down", "1K"]).contains("16 KiB"));
        assert_eq!(
            seedpace(state, &["limit", "--down", "muito"]).status.code(),
            Some(2)
        );

        certo(state, &["remove", prefixo]);
        assert_eq!(cena.lista().torrents.len(), 1);
        assert!(
            cena.destination.join("fotos-da-serra").exists(),
            "sem apagar, fica"
        );

        let rodando = Aberto::iniciar(state, &["run"]);
        rodando.proximo();
        let saida = seedpace(state, &["pause", &dois.id.to_string()]);
        assert_eq!(saida.status.code(), Some(3), "{saida:?}");
        assert_eq!(cena.lista().torrents.len(), 1, "lista não disputa a trava");
        rodando.interromper();
    });
}

#[test]
fn arquivo_alheio_so_e_usado_com_a_confirmacao() {
    com_rede(|| async {
        let cena = Cena::new("fotos-da-serra", 100_000).await;
        let alheio = cena.destination.join("fotos-da-serra/trilha.raw");
        std::fs::create_dir_all(alheio.parent().unwrap()).unwrap();
        std::fs::write(&alheio, b"anotacoes da pessoa").unwrap();
        let antes = sha256(&alheio);
        let baixar = [
            "download",
            texto(&cena.torrent),
            "--dir",
            texto(&cena.destination),
            "--exit-when-done",
        ];

        assert!(recusado(&cena.state, &baixar).contains("trilha.raw"));
        assert_eq!(sha256(&alheio), antes);
        assert!(certo(&cena.state, &["list"]).contains("nenhum torrent"));

        // O magnet é aceito na hora, e a recusa chega junto com os metadados.
        let semeador = semear(
            &cena.root().join("semeador"),
            &cena.torrent,
            &cena.root().join("origem"),
        )
        .await;
        let id = cena.previa(&cena.torrent).id;
        let magnet = format!("magnet:?xt=urn:btih:{id}&tr={}", Tracker::url());
        let pelo_magnet = ["download", &magnet, "--dir", texto(&cena.destination)];
        assert!(recusado(&cena.state, &pelo_magnet).contains("trilha.raw"));
        assert_eq!(sha256(&alheio), antes);
        certo(&cena.state, &["remove", &id.to_string()]);
        semeador.fechar().await.unwrap();
        let duas = ["download", "a.torrent", "b.torrent", "--only", "0"];
        assert_eq!(seedpace(&cena.state, &duas).status.code(), Some(2));

        // Com o conteúdo certo no lugar e a confirmação, nem precisa de quem semeie.
        std::fs::remove_dir_all(cena.destination.join("fotos-da-serra")).unwrap();
        copiar(&cena.origem, &cena.destination.join("fotos-da-serra"));
        let confirmado = [&baixar[..], &["--use-existing"]].concat();
        assert!(certo(&cena.state, &confirmado).contains("100%"));
        assert_eq!(
            hashes(&cena.destination.join("fotos-da-serra")),
            hashes(&cena.origem)
        );
    });
}

/// Devolve a permissão mesmo se o teste falhar, senão a pasta temporária não sai.
struct SoLeitura(PathBuf);

impl Drop for SoLeitura {
    fn drop(&mut self) {
        set_permissions(&self.0, Permissions::from_mode(0o755)).ok();
    }
}

#[test]
fn remover_apagando_so_leva_o_que_e_do_torrent_e_conta_o_que_ficou() {
    com_rede(|| async {
        let cena = Cena::new("fotos-da-serra", 100_000).await;
        let dir = cena.destination.join("fotos-da-serra");
        // O que já existia e não foi escolhido, mais dois arquivos que não são do torrent.
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(cena.origem.join("trilha.raw"), dir.join("trilha.raw")).unwrap();
        std::fs::write(dir.join("notas.txt"), b"notas").unwrap();
        std::fs::write(cena.destination.join("outro.txt"), b"outro").unwrap();
        let ficam = [
            dir.join("trilha.raw"),
            dir.join("notas.txt"),
            cena.destination.join("outro.txt"),
        ];
        let antes = ficam.each_ref().map(|arquivo| sha256(arquivo));

        let semeador = semear(
            &cena.root().join("semeador"),
            &cena.torrent,
            &cena.root().join("origem"),
        )
        .await;
        let previa = cena.previa(&cena.torrent);
        let so = format!(
            "{},{}",
            index(&previa, "cachoeira.raw"),
            index(&previa, "mirante.raw")
        );
        let baixar = [
            "download",
            texto(&cena.torrent),
            "--dir",
            texto(&cena.destination),
            "--only",
            &so,
            "--use-existing",
            "--exit-when-done",
        ];
        certo(&cena.state, &baixar);
        semeador.fechar().await.unwrap();

        let trancada = SoLeitura(dir.join("dia 2"));
        set_permissions(&trancada.0, Permissions::from_mode(0o555)).unwrap();
        let id = previa.id.to_string();
        let error = recusado(&cena.state, &["remove", &id, "--delete-files"]);

        assert!(error.contains("mirante.raw"), "{error}");
        assert!(trancada.0.join("mirante.raw").exists());
        assert!(!dir.join("cachoeira.raw").exists());
        assert_eq!(ficam.each_ref().map(|arquivo| sha256(arquivo)), antes);
        assert!(cena.lista().torrents.is_empty());
    });
}

#[test]
fn ate_ratio_para_o_torrent_na_meta() {
    com_rede(|| async {
        let cena = Cena::new("fotos-da-serra", 100_000).await;
        copiar(&cena.origem, &cena.destination.join("fotos-da-serra"));
        let baixar = [
            "download",
            texto(&cena.torrent),
            "--dir",
            texto(&cena.destination),
            "--use-existing",
            "--until-ratio",
            "0.5",
        ];
        let rodando = Aberto::iniciar(&cena.state, &baixar);
        rodando.esperar_estado(State::Seeding);
        // Quem baixa dele é outro motor, na porta do semeador: o enviado passa do tamanho.
        let outro = seedpace_engine::Engine::abrir(
            &cena.root().join("outro"),
            Some(seedpace_core::Network::local_only(PORTA_SEMEADOR)),
        )
        .await
        .unwrap();
        let id = outro
            .previa(seedpace_core::Source::File(cena.torrent.clone()))
            .await
            .unwrap()
            .id;
        let copia = cena.root().join("copia");
        std::fs::create_dir(&copia).unwrap();
        outro.adicionar(id, em(&copia)).await.unwrap();

        let torrent = rodando.esperar_estado(State::Completed);
        assert!(torrent.uploaded * 2 >= torrent.size, "{torrent:?}");
        outro.fechar().await.unwrap();
        assert_eq!(
            seedpace(
                &cena.state,
                &["download", texto(&cena.torrent), "--until-ratio", "0"]
            )
            .status
            .code(),
            Some(2)
        );
    });
}
