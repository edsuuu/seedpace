#![allow(clippy::unwrap_used, reason = "código de teste")]

mod apoio;

use std::path::{Path, PathBuf};

use apoio::*;
use correnteza_motor::Motor;
use correnteza_nucleo::{Adicao, Erro, Estado, Fonte, Previa, Rede};

/// Um `.torrent` de três arquivos, um cliente sem ninguém semeando e uma pasta de destino vazia.
struct Cenario {
    _temporaria: tempfile::TempDir,
    motor: Motor,
    origem: PathBuf,
    destino: PathBuf,
    previa: Previa,
}

async fn cenario() -> Cenario {
    let temporaria = pasta_temporaria();
    let raiz = temporaria.path();
    let origem = gerar_arquivos(&raiz.join("origem"), "fotos-da-serra", 100_000);
    let torrent = raiz.join("fotos.torrent");
    criar_torrent(&origem, &torrent).await;
    let destino = raiz.join("destino");
    std::fs::create_dir(&destino).unwrap();
    let rede = Some(Rede::so_local(PORTA_CLIENTE));
    let motor = Motor::abrir(&raiz.join("estado"), rede).await.unwrap();
    let previa = motor.previa(Fonte::Arquivo(torrent)).await.unwrap();
    Cenario {
        _temporaria: temporaria,
        motor,
        origem,
        destino,
        previa,
    }
}

fn em(pasta: &Path) -> Adicao {
    Adicao {
        pasta: pasta.to_owned(),
        ..Default::default()
    }
}

#[test]
fn baixa_na_subpasta_do_torrent_e_continua_na_lista_ao_reabrir() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let raiz = temporaria.path();
        let origem = gerar_arquivos(&raiz.join("origem"), "fotos-da-serra", 1 << 20);
        let torrent = raiz.join("fotos.torrent");
        criar_torrent(&origem, &torrent).await;
        let semeador = semear(&raiz.join("semeador"), &torrent, &raiz.join("origem")).await;

        let (estado, destino) = (raiz.join("estado"), raiz.join("destino"));
        std::fs::create_dir(&destino).unwrap();
        let rede = Some(Rede::so_local(PORTA_CLIENTE));
        let cliente = Motor::abrir(&estado, rede).await.unwrap();
        let previa = cliente.previa(Fonte::Arquivo(torrent)).await.unwrap();
        assert!(
            hashes(&destino).is_empty(),
            "a prévia não escreve no destino"
        );
        cliente.adicionar(previa.id, em(&destino)).await.unwrap();
        cliente.adicionar(previa.id, em(&destino)).await.unwrap();
        let semeando = |retrato: &correnteza_nucleo::Retrato| {
            retrato.torrents.len() == 1 && retrato.torrents[0].estado == Estado::Semeando
        };
        esperar(&cliente, previa.id, "semeando", semeando).await;
        assert_eq!(hashes(&destino.join("fotos-da-serra")), hashes(&origem));
        cliente.fechar().await.unwrap();

        let cliente = Motor::abrir(&estado, rede).await.unwrap();
        esperar(&cliente, previa.id, "semeando depois de reabrir", semeando).await;
        assert_eq!(cliente.retrato().torrents[0].baixado, previa.total);
        cliente.fechar().await.unwrap();
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn arquivo_alheio_de_mesmo_nome_e_recusado_e_fica_igual() {
    com_rede(|| async {
        let Cenario {
            _temporaria,
            motor,
            destino,
            previa,
            ..
        } = cenario().await;
        let alheio = destino.join("fotos-da-serra/trilha.raw");
        std::fs::create_dir(destino.join("fotos-da-serra")).unwrap();
        std::fs::write(&alheio, "anotações da pessoa").unwrap();
        let antes = hashes(&destino);

        let erro = motor.adicionar(previa.id, em(&destino)).await.unwrap_err();

        let existentes = vec![alheio];
        assert_eq!(erro, Erro::DestinoOcupado { existentes });
        assert_eq!(hashes(&destino), antes);
        assert!(motor.retrato().torrents.is_empty());
    });
}

#[test]
fn arquivo_maior_e_recusado_mesmo_com_confirmacao() {
    com_rede(|| async {
        let Cenario {
            _temporaria,
            motor,
            destino,
            previa,
            ..
        } = cenario().await;
        let alheio = destino.join("fotos-da-serra/trilha.raw");
        std::fs::create_dir(destino.join("fotos-da-serra")).unwrap();
        std::fs::write(&alheio, vec![7; 300_000]).unwrap();
        let antes = hashes(&destino);

        let adicao = Adicao {
            usar_existentes: true,
            ..em(&destino)
        };
        let erro = motor.adicionar(previa.id, adicao).await.unwrap_err();

        assert_eq!(erro, Erro::ArquivoMaior { caminho: alheio });
        assert_eq!(hashes(&destino), antes);
    });
}

/// Sem `name`, a librqbit grava em `torrent-content`.
#[test]
fn torrent_solto_sem_nome_nao_toca_no_arquivo_da_pessoa() {
    com_rede(|| async {
        let Cenario {
            _temporaria,
            motor,
            destino,
            ..
        } = cenario().await;
        std::fs::write(destino.join("torrent-content"), vec![7; 300_000]).unwrap();
        let antes = hashes(&destino);
        let torrent = destino.parent().unwrap().join("sem-nome.torrent");
        let bytes = b"d4:infod6:lengthi10e12:piece lengthi16384e6:pieces20:hhhhhhhhhhhhhhhhhhhhee";
        std::fs::write(&torrent, bytes).unwrap();

        let resultado = match motor.previa(Fonte::Arquivo(torrent)).await {
            Ok(previa) => motor.adicionar(previa.id, em(&destino)).await,
            Err(erro) => Err(erro),
        };
        motor.fechar().await.unwrap();

        assert_eq!(hashes(&destino), antes);
        assert!(
            matches!(resultado, Err(Erro::TorrentInvalido(_))),
            "{resultado:?}"
        );
    });
}

#[test]
fn destino_de_outro_torrent_da_lista_e_recusado() {
    com_rede(|| async {
        let Cenario {
            _temporaria,
            motor,
            origem,
            destino,
            previa,
        } = cenario().await;
        motor.adicionar(previa.id, em(&destino)).await.unwrap();
        // Mesmos nomes, outro tamanho de pedaço: outro info hash.
        let bytes = correnteza_motor::criar(&origem, vec![], Some(PEDACO / 2))
            .await
            .unwrap();
        let torrent = destino.parent().unwrap().join("outro.torrent");
        std::fs::write(&torrent, bytes).unwrap();
        let outro = motor.previa(Fonte::Arquivo(torrent)).await.unwrap();

        let adicao = Adicao {
            usar_existentes: true,
            ..em(&destino)
        };
        let erro = motor.adicionar(outro.id, adicao).await.unwrap_err();

        assert!(
            matches!(erro, Erro::DestinoDeOutro { de, .. } if de == previa.id),
            "{erro}"
        );
    });
}

/// Dizer Ok aqui faria o CLI sair com 0 sem baixar o que a pessoa pediu.
#[test]
fn torrent_da_lista_com_outra_pasta_ou_outros_arquivos_e_recusado() {
    com_rede(|| async {
        let Cenario {
            _temporaria,
            motor,
            destino,
            previa,
            ..
        } = cenario().await;
        let outra = destino.parent().unwrap().join("outra");
        std::fs::create_dir(&outra).unwrap();
        let so = |indices: &[usize], pasta| Adicao {
            arquivos: Some(indices.to_vec()),
            ..em(pasta)
        };
        motor
            .adicionar(previa.id, so(&[0], &destino))
            .await
            .unwrap();

        let diferentes = [
            em(&outra),
            em(&destino),
            so(&[0], &outra),
            so(&[1], &destino),
            so(&[0, 9], &destino),
        ];
        for adicao in diferentes {
            let resultado = motor.adicionar(previa.id, adicao.clone()).await;
            assert!(matches!(resultado, Err(Erro::Motor(_))), "{adicao:?}");
        }
        motor
            .adicionar(previa.id, so(&[0], &destino))
            .await
            .unwrap();

        let retrato = motor.retrato();
        assert_eq!(retrato.torrents.len(), 1);
        assert_eq!(retrato.torrents[0].tamanho, previa.arquivos[0].tamanho);
        assert!(hashes(&outra).is_empty());
    });
}

#[test]
fn pedir_todos_os_arquivos_pelo_indice_e_o_mesmo_que_nao_escolher() {
    com_rede(|| async {
        let Cenario {
            _temporaria,
            motor,
            destino,
            previa,
            ..
        } = cenario().await;
        motor.adicionar(previa.id, em(&destino)).await.unwrap();
        let todos = Adicao {
            arquivos: Some(vec![2, 0, 1, 1]),
            ..em(&destino)
        };
        motor.adicionar(previa.id, todos).await.unwrap();
        assert_eq!(motor.retrato().torrents.len(), 1);
    });
}

#[cfg(unix)]
#[test]
fn link_simbolico_para_fora_da_pasta_e_recusado() {
    com_rede(|| async {
        let Cenario {
            _temporaria,
            motor,
            destino,
            previa,
            ..
        } = cenario().await;
        let fora = destino.parent().unwrap().join("fora");
        std::fs::create_dir(&fora).unwrap();
        std::os::unix::fs::symlink(&fora, destino.join("fotos-da-serra")).unwrap();

        let adicao = Adicao {
            usar_existentes: true,
            ..em(&destino)
        };
        let erro = motor.adicionar(previa.id, adicao).await.unwrap_err();

        assert!(matches!(erro, Erro::CaminhoRecusado { .. }), "{erro}");
        assert!(hashes(&fora).is_empty());
    });
}

#[test]
fn pasta_que_nao_existe_e_indice_que_nao_existe_sao_recusados() {
    com_rede(|| async {
        let Cenario {
            _temporaria,
            motor,
            destino,
            previa,
            ..
        } = cenario().await;
        let sumida = em(&destino.join("sumida"));
        let sem_indice = Adicao {
            arquivos: Some(vec![0, 9]),
            ..em(&destino)
        };
        let sem_escolha = Adicao {
            arquivos: Some(vec![]),
            ..em(&destino)
        };
        for adicao in [sumida, sem_indice, sem_escolha] {
            assert!(motor.adicionar(previa.id, adicao).await.is_err());
        }
        assert!(hashes(&destino).is_empty());
    });
}

#[test]
fn torrent_acima_de_32_mib_e_recusado() {
    com_rede(|| async {
        let Cenario {
            _temporaria,
            motor,
            destino,
            ..
        } = cenario().await;
        let grande = destino.join("grande.torrent");
        std::fs::File::create(&grande)
            .unwrap()
            .set_len((32 << 20) + 1)
            .unwrap();
        let erro = motor.previa(Fonte::Arquivo(grande)).await.unwrap_err();
        assert!(matches!(erro, Erro::TorrentInvalido(_)), "{erro}");
    });
}

#[test]
fn porta_ocupada_volta_como_erro() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let rede = Some(Rede::so_local(PORTA_TRACKER));
        assert!(Motor::abrir(temporaria.path(), rede).await.is_err());
    });
}
