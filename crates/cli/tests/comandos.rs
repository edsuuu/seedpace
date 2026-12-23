//! Cada comando pelo binário: saída, código de retorno e o que fica no disco.
#![allow(clippy::unwrap_used, reason = "código de teste")]
#![cfg(unix)]

#[path = "../../motor/tests/apoio/mod.rs"]
mod apoio;
mod comum;

use std::{
    fs::{Permissions, set_permissions},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use apoio::*;
use comum::{Aberto, certo, correnteza, recusado, texto};
use correnteza_nucleo::{Estado, Previa, Retrato};

/// Um `.torrent` de três arquivos e uma pasta de destino vazia, sem motor aberto neste processo.
struct Cena {
    temporaria: tempfile::TempDir,
    estado: PathBuf,
    torrent: PathBuf,
    origem: PathBuf,
    destino: PathBuf,
}

impl Cena {
    async fn nova(nome: &str, bytes_por_arquivo: usize) -> Self {
        let temporaria = pasta_temporaria();
        let raiz = temporaria.path();
        let origem = gerar_arquivos(&raiz.join("origem"), nome, bytes_por_arquivo);
        let torrent = raiz.join(format!("{nome}.torrent"));
        criar_torrent(&origem, &torrent).await;
        let destino = raiz.join("destino");
        std::fs::create_dir(&destino).unwrap();
        Self {
            estado: raiz.join("estado"),
            temporaria,
            torrent,
            origem,
            destino,
        }
    }

    fn raiz(&self) -> &Path {
        self.temporaria.path()
    }

    fn previa(&self, torrent: &Path) -> Previa {
        serde_json::from_str(&certo(
            &self.estado,
            &["arquivos", texto(torrent), "--json"],
        ))
        .unwrap()
    }

    fn lista(&self) -> Retrato {
        serde_json::from_str(&certo(&self.estado, &["lista", "--json"])).unwrap()
    }
}

fn indice(previa: &Previa, nome: &str) -> String {
    let arquivo = previa
        .arquivos
        .iter()
        .find(|arquivo| arquivo.caminho.ends_with(nome));
    arquivo.unwrap().indice.to_string()
}

#[test]
fn arquivos_e_lista_nao_abrem_o_motor_nem_mudam_nada() {
    com_rede(|| async {
        let cena = Cena::nova("fotos-da-serra", 100_000).await;

        assert!(certo(&cena.estado, &["lista"]).contains("nenhum torrent"));
        assert_eq!(certo(&cena.estado, &["lista", "--json"]), "");
        let saida = certo(&cena.estado, &["arquivos", texto(&cena.torrent)]);
        assert!(saida.contains("mirante.raw"), "{saida}");
        assert_eq!(cena.previa(&cena.torrent).arquivos.len(), 3);
        assert!(!cena.estado.exists(), "nada foi criado");
    });
}

#[test]
fn muda_e_grava_e_a_segunda_instancia_sai_com_3() {
    com_rede(|| async {
        let cena = Cena::nova("fotos-da-serra", 100_000).await;
        let outra = Cena::nova("disco-ao-vivo-flac", 50_000).await;
        let estado = &cena.estado;
        for torrent in [&cena.torrent, &outra.torrent] {
            let argumentos = [
                "baixar",
                texto(torrent),
                "--pasta",
                texto(&cena.destino),
                "--parado",
            ];
            certo(estado, &argumentos);
        }
        let (um, dois) = (cena.previa(&cena.torrent), cena.previa(&outra.torrent));
        let prefixo = &um.id.to_string()[..8];
        assert_eq!(cena.lista().torrents.len(), 2);
        assert_eq!(cena.lista().torrents[0].estado, Estado::Parado);

        for comando in ["pausar", "retomar", "verificar", "remover"] {
            let erro = recusado(estado, &[comando, "ffffffffffff"]);
            assert!(erro.contains("ffffffffffff"), "{erro}");
        }
        assert!(recusado(estado, &["fila", "nao-e-hash", "1"]).contains("nao-e-hash"));
        assert!(recusado(estado, &["pausar", ""]).contains("lista"));
        assert_eq!(
            correnteza(estado, &["fila", prefixo, "0"]).status.code(),
            Some(2)
        );

        certo(estado, &["fila", &dois.id.to_string(), "1"]);
        assert_eq!(cena.lista().torrents[0].id, dois.id);
        certo(estado, &["retomar", prefixo]);
        assert_ne!(cena.lista().torrents[1].estado, Estado::Parado);
        certo(estado, &["pausar", prefixo]);
        assert_eq!(cena.lista().torrents[1].estado, Estado::Parado);
        certo(estado, &["verificar", prefixo]);

        certo(estado, &["limite", "--descida", "2M", "--subida", "500K"]);
        let limites = cena.lista().config;
        assert_eq!(limites.limite_descida, Some(2 << 20));
        assert_eq!(limites.limite_subida, Some(500 << 10));
        certo(estado, &["limite", "--subida", "0"]);
        assert!(certo(estado, &["limite"]).contains("sem limite"));
        assert_eq!(cena.lista().config.limite_descida, Some(2 << 20));
        assert!(recusado(estado, &["limite", "--descida", "1K"]).contains("16 KiB"));
        assert_eq!(
            correnteza(estado, &["limite", "--descida", "muito"])
                .status
                .code(),
            Some(2)
        );

        certo(estado, &["remover", prefixo]);
        assert_eq!(cena.lista().torrents.len(), 1);
        assert!(
            cena.destino.join("fotos-da-serra").exists(),
            "sem apagar, fica"
        );

        let rodando = Aberto::iniciar(estado, &["rodar"]);
        rodando.proximo();
        let saida = correnteza(estado, &["pausar", &dois.id.to_string()]);
        assert_eq!(saida.status.code(), Some(3), "{saida:?}");
        assert_eq!(cena.lista().torrents.len(), 1, "lista não disputa a trava");
        rodando.interromper();
    });
}

#[test]
fn arquivo_alheio_so_e_usado_com_a_confirmacao() {
    com_rede(|| async {
        let cena = Cena::nova("fotos-da-serra", 100_000).await;
        let alheio = cena.destino.join("fotos-da-serra/trilha.raw");
        std::fs::create_dir_all(alheio.parent().unwrap()).unwrap();
        std::fs::write(&alheio, b"anotacoes da pessoa").unwrap();
        let antes = sha256(&alheio);
        let baixar = [
            "baixar",
            texto(&cena.torrent),
            "--pasta",
            texto(&cena.destino),
            "--sair-ao-concluir",
        ];

        assert!(recusado(&cena.estado, &baixar).contains("trilha.raw"));
        assert_eq!(sha256(&alheio), antes);
        assert!(certo(&cena.estado, &["lista"]).contains("nenhum torrent"));

        // O magnet é aceito na hora, e a recusa chega junto com os metadados.
        let semeador = semear(
            &cena.raiz().join("semeador"),
            &cena.torrent,
            &cena.raiz().join("origem"),
        )
        .await;
        let id = cena.previa(&cena.torrent).id;
        let magnet = format!("magnet:?xt=urn:btih:{id}&tr={}", Tracker::url());
        let pelo_magnet = ["baixar", &magnet, "--pasta", texto(&cena.destino)];
        assert!(recusado(&cena.estado, &pelo_magnet).contains("trilha.raw"));
        assert_eq!(sha256(&alheio), antes);
        certo(&cena.estado, &["remover", &id.to_string()]);
        semeador.fechar().await.unwrap();
        let duas = ["baixar", "a.torrent", "b.torrent", "--so", "0"];
        assert_eq!(correnteza(&cena.estado, &duas).status.code(), Some(2));

        // Com o conteúdo certo no lugar e a confirmação, nem precisa de quem semeie.
        std::fs::remove_dir_all(cena.destino.join("fotos-da-serra")).unwrap();
        copiar(&cena.origem, &cena.destino.join("fotos-da-serra"));
        let confirmado = [&baixar[..], &["--usar-existentes"]].concat();
        assert!(certo(&cena.estado, &confirmado).contains("100%"));
        assert_eq!(
            hashes(&cena.destino.join("fotos-da-serra")),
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
        let cena = Cena::nova("fotos-da-serra", 100_000).await;
        let pasta = cena.destino.join("fotos-da-serra");
        // O que já existia e não foi escolhido, mais dois arquivos que não são do torrent.
        std::fs::create_dir_all(&pasta).unwrap();
        std::fs::copy(cena.origem.join("trilha.raw"), pasta.join("trilha.raw")).unwrap();
        std::fs::write(pasta.join("notas.txt"), b"notas").unwrap();
        std::fs::write(cena.destino.join("outro.txt"), b"outro").unwrap();
        let ficam = [
            pasta.join("trilha.raw"),
            pasta.join("notas.txt"),
            cena.destino.join("outro.txt"),
        ];
        let antes = ficam.each_ref().map(|arquivo| sha256(arquivo));

        let semeador = semear(
            &cena.raiz().join("semeador"),
            &cena.torrent,
            &cena.raiz().join("origem"),
        )
        .await;
        let previa = cena.previa(&cena.torrent);
        let so = format!(
            "{},{}",
            indice(&previa, "cachoeira.raw"),
            indice(&previa, "mirante.raw")
        );
        let baixar = [
            "baixar",
            texto(&cena.torrent),
            "--pasta",
            texto(&cena.destino),
            "--so",
            &so,
            "--usar-existentes",
            "--sair-ao-concluir",
        ];
        certo(&cena.estado, &baixar);
        semeador.fechar().await.unwrap();

        let trancada = SoLeitura(pasta.join("dia 2"));
        set_permissions(&trancada.0, Permissions::from_mode(0o555)).unwrap();
        let id = previa.id.to_string();
        let erro = recusado(&cena.estado, &["remover", &id, "--apagar-arquivos"]);

        assert!(erro.contains("mirante.raw"), "{erro}");
        assert!(trancada.0.join("mirante.raw").exists());
        assert!(!pasta.join("cachoeira.raw").exists());
        assert_eq!(ficam.each_ref().map(|arquivo| sha256(arquivo)), antes);
        assert!(cena.lista().torrents.is_empty());
    });
}

#[test]
fn ate_ratio_para_o_torrent_na_meta() {
    com_rede(|| async {
        let cena = Cena::nova("fotos-da-serra", 100_000).await;
        copiar(&cena.origem, &cena.destino.join("fotos-da-serra"));
        let baixar = [
            "baixar",
            texto(&cena.torrent),
            "--pasta",
            texto(&cena.destino),
            "--usar-existentes",
            "--ate-ratio",
            "0.5",
        ];
        let rodando = Aberto::iniciar(&cena.estado, &baixar);
        rodando.esperar_estado(Estado::Semeando);
        // Quem baixa dele é outro motor, na porta do semeador: o enviado passa do tamanho.
        let outro = correnteza_motor::Motor::abrir(
            &cena.raiz().join("outro"),
            Some(correnteza_nucleo::Rede::so_local(PORTA_SEMEADOR)),
        )
        .await
        .unwrap();
        let id = outro
            .previa(correnteza_nucleo::Fonte::Arquivo(cena.torrent.clone()))
            .await
            .unwrap()
            .id;
        let copia = cena.raiz().join("copia");
        std::fs::create_dir(&copia).unwrap();
        outro.adicionar(id, em(&copia)).await.unwrap();

        let torrent = rodando.esperar_estado(Estado::Concluido);
        assert!(torrent.enviado * 2 >= torrent.tamanho, "{torrent:?}");
        outro.fechar().await.unwrap();
        assert_eq!(
            correnteza(
                &cena.estado,
                &["baixar", texto(&cena.torrent), "--ate-ratio", "0"]
            )
            .status
            .code(),
            Some(2)
        );
    });
}
