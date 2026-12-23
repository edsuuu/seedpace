#![allow(clippy::unwrap_used, reason = "código de teste")]

mod apoio;

use apoio::*;
use correnteza_motor::Motor;
use correnteza_nucleo::{Adicao, Erro, Estado, Fonte, Id, Rede};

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

/// A librqbit acrescenta um hash a mais nesse caso, comum em imagem de disco.
#[test]
fn cria_torrent_de_tamanho_multiplo_exato_do_pedaco() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let raiz = temporaria.path();
        std::fs::create_dir(raiz.join("origem")).unwrap();
        let iso = raiz.join("origem/distribuicao-exemplo.iso");
        std::fs::write(&iso, conteudo(1, 3 * PEDACO as usize)).unwrap();
        let torrent = raiz.join("iso.torrent");
        criar_torrent(&iso, &torrent).await;
        let semeador = semear(&raiz.join("semeador"), &torrent, &raiz.join("origem")).await;
        let id = semeador.retrato().torrents[0].id;
        assert_eq!(semeador.detalhe(id).await.unwrap().total_pedacos, 3);
    });
}

/// Se o arquivo vazio sai por último na leitura da pasta, a librqbit esquece o hash do último pedaço.
#[test]
fn pasta_com_arquivo_vazio_cria_torrent_ou_explica_por_que_nao() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        for nome in ["aaa", "mmm", "zzz"] {
            let pasta = temporaria.path().join(nome);
            std::fs::create_dir(&pasta).unwrap();
            std::fs::write(pasta.join("trilha.raw"), conteudo(1, 1000)).unwrap();
            std::fs::write(pasta.join(nome), "").unwrap();
            if let Err(erro) = correnteza_motor::criar(&pasta, vec![], None).await {
                assert!(erro.to_string().contains("arquivo vazio"), "{erro}");
            }
        }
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
            ..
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

#[test]
fn arquivos_iguais_no_destino_com_confirmacao_sao_conferidos_e_semeados() {
    com_rede(|| async {
        let cena = cenario().await;
        let pasta_final = cena.destino.join("fotos-da-serra");
        copiar(&cena.origem, &pasta_final);

        let erro = cena
            .motor
            .adicionar(cena.previa.id, em(&cena.destino))
            .await;
        assert!(matches!(erro, Err(Erro::DestinoOcupado { existentes }) if existentes.len() == 3));
        let adicao = Adicao {
            usar_existentes: true,
            ..em(&cena.destino)
        };
        cena.motor.adicionar(cena.previa.id, adicao).await.unwrap();

        esperar_estado(&cena.motor, cena.previa.id, Estado::Semeando).await;
        assert_eq!(
            resumo(&cena.motor, cena.previa.id).baixado,
            cena.previa.total
        );
        assert_eq!(hashes(&pasta_final), hashes(&cena.origem));
    });
}

#[test]
fn adicionado_parado_confere_e_fica_parado_ate_retomar() {
    com_rede(|| async {
        let cena = cenario().await;
        let raiz = cena.destino.parent().unwrap();
        let semeador = semear(&raiz.join("semeador"), &cena.torrent, &raiz.join("origem")).await;
        let id = cena.previa.id;
        let adicao = Adicao {
            parado: true,
            ..em(&cena.destino)
        };
        cena.motor.adicionar(id, adicao).await.unwrap();
        esperar_estado(&cena.motor, id, Estado::Parado).await;
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let parado = resumo(&cena.motor, id);
        assert_eq!((parado.estado, parado.baixado), (Estado::Parado, 0));

        cena.motor.retomar(id).await.unwrap();
        esperar_estado(&cena.motor, id, Estado::Semeando).await;
        cena.motor.pausar(id).await.unwrap();
        assert_eq!(resumo(&cena.motor, id).estado, Estado::Concluido);
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn id_que_nao_existe_e_erro_em_toda_acao() {
    com_rede(|| async {
        let motor = cenario().await.motor;
        let id = Id([7; 20]);
        let fora = Err(Erro::NaoEncontrado(id));
        assert_eq!(motor.pausar(id).await, fora);
        assert_eq!(motor.retomar(id).await, fora);
        assert_eq!(motor.remover(id, true).await, fora);
        assert_eq!(motor.verificar(id).await, fora);
        assert_eq!(motor.mover_na_fila(id, 0).await, fora);
        assert_eq!(motor.detalhe(id).await, Err(Erro::NaoEncontrado(id)));
        assert_eq!(motor.escolher_arquivos(id, vec![0]).await, fora);
        assert_eq!(motor.adicionar(id, Adicao::default()).await, fora);
        let previa = motor.previa(Fonte::Pendente(id)).await;
        assert_eq!(previa, Err(Erro::NaoEncontrado(id)));
    });
}

#[test]
fn escolher_mais_um_arquivo_baixa_o_que_faltava() {
    com_rede(|| async {
        let cena = cenario().await;
        let raiz = cena.destino.parent().unwrap();
        let semeador = semear(&raiz.join("semeador"), &cena.torrent, &raiz.join("origem")).await;
        let (id, motor) = (cena.previa.id, &cena.motor);
        let adicao = Adicao {
            arquivos: Some(vec![0]),
            ..em(&cena.destino)
        };
        motor.adicionar(id, adicao).await.unwrap();
        esperar_estado(motor, id, Estado::Semeando).await;
        assert_eq!(resumo(motor, id).tamanho, cena.previa.arquivos[0].tamanho);

        assert!(motor.escolher_arquivos(id, vec![]).await.is_err());
        assert!(motor.escolher_arquivos(id, vec![0, 9]).await.is_err());
        motor.escolher_arquivos(id, vec![0, 1, 2]).await.unwrap();
        esperar(motor, id, "tudo baixado", |retrato| {
            retrato.torrents[0].baixado == cena.previa.total
                && retrato.torrents[0].estado == Estado::Semeando
        })
        .await;

        assert_eq!(
            hashes(&cena.destino.join("fotos-da-serra")),
            hashes(&cena.origem)
        );
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn remover_apagando_poupa_o_que_ja_existia_e_nao_foi_escolhido() {
    com_rede(|| async {
        let cena = cenario().await;
        let pasta_final = cena.destino.join("fotos-da-serra");
        copiar(&cena.origem, &pasta_final);
        std::fs::write(pasta_final.join("dia 2/diario.txt"), "da pessoa").unwrap();
        let ja_existia = &cena.previa.arquivos[1].caminho;
        let antes = sha256(&pasta_final.join(ja_existia));
        let adicao = Adicao {
            arquivos: Some(vec![0, 2]),
            usar_existentes: true,
            ..em(&cena.destino)
        };
        cena.motor.adicionar(cena.previa.id, adicao).await.unwrap();
        esperar_estado(&cena.motor, cena.previa.id, Estado::Semeando).await;

        cena.motor.remover(cena.previa.id, true).await.unwrap();

        assert!(cena.motor.retrato().torrents.is_empty());
        assert_eq!(sha256(&pasta_final.join(ja_existia)), antes);
        let mut ficaram: Vec<_> = hashes(&pasta_final)
            .into_iter()
            .map(|(caminho, _)| caminho)
            .collect();
        ficaram.retain(|caminho| caminho != ja_existia);
        assert_eq!(ficaram, [std::path::Path::new("dia 2/diario.txt")]);
        cena.motor.fechar().await.unwrap();
        assert!(abrir(&cena.estado).await.retrato().torrents.is_empty());
    });
}

#[test]
fn remover_sem_apagar_deixa_os_arquivos_e_apagando_leva_a_pasta_vazia() {
    com_rede(|| async {
        let cena = cenario().await;
        let raiz = cena.destino.parent().unwrap();
        let semeador = semear(&raiz.join("semeador"), &cena.torrent, &raiz.join("origem")).await;
        let (id, motor) = (cena.previa.id, &cena.motor);
        motor.adicionar(id, em(&cena.destino)).await.unwrap();
        esperar_estado(motor, id, Estado::Semeando).await;
        motor.remover(id, false).await.unwrap();
        assert!(motor.retrato().torrents.is_empty());
        assert_eq!(
            hashes(&cena.destino.join("fotos-da-serra")),
            hashes(&cena.origem)
        );

        std::fs::remove_dir_all(cena.destino.join("fotos-da-serra")).unwrap();
        motor.previa(Fonte::Arquivo(cena.torrent)).await.unwrap();
        motor.adicionar(id, em(&cena.destino)).await.unwrap();
        esperar_estado(motor, id, Estado::Semeando).await;
        motor.remover(id, true).await.unwrap();
        assert_eq!(std::fs::read_dir(&cena.destino).unwrap().count(), 0);
        semeador.fechar().await.unwrap();
    });
}

/// O destino de um arquivo solto é a pasta da pessoa: ela nunca é apagada, nem vazia.
#[test]
fn remover_apagando_arquivo_solto_mantem_a_pasta_escolhida() {
    com_rede(|| async {
        let cena = cenario().await;
        let solto = cena.origem.join("trilha.raw");
        let torrent = cena.destino.parent().unwrap().join("solto.torrent");
        criar_torrent(&solto, &torrent).await;
        let id = cena.motor.previa(Fonte::Arquivo(torrent)).await.unwrap().id;
        cena.motor.adicionar(id, em(&cena.destino)).await.unwrap();
        esperar_estado(&cena.motor, id, Estado::Baixando).await;
        cena.motor.remover(id, true).await.unwrap();
        assert_eq!(std::fs::read_dir(&cena.destino).unwrap().count(), 0);
    });
}

#[cfg(unix)]
fn permitir(pasta: &std::path::Path, modo: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(pasta, std::fs::Permissions::from_mode(modo)).unwrap();
}

#[cfg(unix)]
#[test]
fn arquivo_que_nao_pode_ser_apagado_volta_na_lista_e_continua_no_disco() {
    com_rede(|| async {
        let cena = cenario().await;
        let pasta_final = cena.destino.join("fotos-da-serra");
        copiar(&cena.origem, &pasta_final);
        let adicao = Adicao {
            usar_existentes: true,
            ..em(&cena.destino)
        };
        cena.motor.adicionar(cena.previa.id, adicao).await.unwrap();
        esperar_estado(&cena.motor, cena.previa.id, Estado::Semeando).await;
        let preso = pasta_final.join("dia 2/mirante.raw");
        let antes = sha256(&preso);
        permitir(&pasta_final.join("dia 2"), 0o555);

        let erro = cena.motor.remover(cena.previa.id, true).await.unwrap_err();
        permitir(&pasta_final.join("dia 2"), 0o755);

        let Erro::NaoApagados { restaram } = erro else {
            panic!("{erro}")
        };
        assert_eq!(restaram.len(), 1);
        assert_eq!(restaram[0].0, preso);
        assert!(!restaram[0].1.is_empty());
        assert_eq!(sha256(&preso), antes);
        assert!(!pasta_final.join("trilha.raw").exists());
        assert!(cena.motor.retrato().torrents.is_empty());
    });
}

/// A pasta virou um link para fora depois que o torrent entrou na lista.
#[cfg(unix)]
#[test]
fn remover_apagando_nao_segue_link_para_fora() {
    com_rede(|| async {
        let cena = cenario().await;
        let pasta_final = cena.destino.join("fotos-da-serra");
        copiar(&cena.origem, &pasta_final);
        let adicao = Adicao {
            usar_existentes: true,
            ..em(&cena.destino)
        };
        cena.motor.adicionar(cena.previa.id, adicao).await.unwrap();
        esperar_estado(&cena.motor, cena.previa.id, Estado::Semeando).await;
        let fora = cena.destino.parent().unwrap().join("fora");
        std::fs::rename(pasta_final.join("dia 2"), &fora).unwrap();
        std::os::unix::fs::symlink(&fora, pasta_final.join("dia 2")).unwrap();
        let antes = hashes(&fora);

        let erro = cena.motor.remover(cena.previa.id, true).await.unwrap_err();

        assert!(matches!(erro, Erro::NaoApagados { restaram } if restaram.len() == 1));
        assert_eq!(hashes(&fora), antes);
    });
}

#[cfg(unix)]
#[test]
fn pasta_sem_permissao_deixa_com_erro_sem_derrubar_os_outros() {
    com_rede(|| async {
        let cena = cenario().await;
        let raiz = cena.destino.parent().unwrap();
        let outra_origem = gerar_arquivos(&raiz.join("origem"), "disco-ao-vivo-flac", 50_000);
        let outro = raiz.join("disco.torrent");
        criar_torrent(&outra_origem, &outro).await;
        let outro = cena.motor.previa(Fonte::Arquivo(outro)).await.unwrap().id;
        let livre = raiz.join("livre");
        std::fs::create_dir(&livre).unwrap();
        cena.motor.adicionar(outro, em(&livre)).await.unwrap();

        permitir(&cena.destino, 0o555);
        let id = cena.previa.id;
        let resultado = cena.motor.adicionar(id, em(&cena.destino)).await;
        assert!(matches!(resultado, Err(Erro::Motor(_))), "{resultado:?}");
        let com_erro = resumo(&cena.motor, id);
        assert_eq!(com_erro.estado, Estado::ComErro);
        assert!(com_erro.erro.is_some());
        esperar_estado(&cena.motor, outro, Estado::Baixando).await;
        assert!(cena.motor.retomar(id).await.is_err());

        permitir(&cena.destino, 0o755);
        cena.motor.retomar(id).await.unwrap();
        esperar_estado(&cena.motor, id, Estado::Baixando).await;
    });
}

/// A librqbit nunca aceitou o torrent: o que apareceu na pasta depois é da pessoa.
#[cfg(unix)]
#[test]
fn tentar_de_novo_nao_escreve_em_arquivo_que_a_pessoa_pos_depois_sem_confirmar() {
    com_rede(|| async {
        let mut cena = cenario().await;
        let raiz = cena.destino.parent().unwrap().to_owned();
        let id = cena.previa.id;
        let da_pessoa = cena.destino.join("fotos-da-serra/trilha.raw");
        let sem_a_trilha = cena.previa.arquivos.iter();
        let sem_a_trilha: Vec<_> = sem_a_trilha
            .filter(|arquivo| arquivo.caminho != std::path::Path::new("trilha.raw"))
            .map(|arquivo| arquivo.indice)
            .collect();
        let pedido = |usar_existentes| Adicao {
            arquivos: Some(sem_a_trilha.clone()),
            usar_existentes,
            ..em(&cena.destino)
        };
        permitir(&cena.destino, 0o555);
        assert!(cena.motor.adicionar(id, pedido(false)).await.is_err());
        permitir(&cena.destino, 0o755);
        std::fs::create_dir(cena.destino.join("fotos-da-serra")).unwrap();
        std::fs::write(&da_pessoa, "da pessoa").unwrap();
        let semeador = semear(&raiz.join("semeador"), &cena.torrent, &raiz.join("origem")).await;

        let recusa = Err(Erro::DestinoOcupado {
            existentes: vec![da_pessoa.clone()],
        });
        assert_eq!(cena.motor.retomar(id).await, recusa);
        assert_eq!(cena.motor.verificar(id).await, recusa);
        assert_eq!(cena.motor.adicionar(id, pedido(false)).await, recusa);
        cena.motor.fechar().await.unwrap();
        cena.motor = abrir(&cena.estado).await;
        assert_eq!(resumo(&cena.motor, id).estado, Estado::ComErro);
        assert_eq!(std::fs::read(&da_pessoa).unwrap(), b"da pessoa");

        // O mesmo pedido com a confirmação segue, e o arquivo passa a contar como já existente.
        cena.motor.adicionar(id, pedido(true)).await.unwrap();
        esperar_estado(&cena.motor, id, Estado::Semeando).await;
        cena.motor.remover(id, true).await.unwrap();
        let ficaram = hashes(&cena.destino);
        assert_eq!(ficaram.len(), 1);
        assert!(da_pessoa.exists());
        semeador.fechar().await.unwrap();
    });
}

#[cfg(unix)]
#[test]
fn remover_apagando_poupa_arquivo_nao_confirmado_de_torrent_que_nunca_foi_aceito() {
    com_rede(|| async {
        let cena = cenario().await;
        let id = cena.previa.id;
        let pasta_final = cena.destino.join("fotos-da-serra");
        permitir(&cena.destino, 0o555);
        assert!(cena.motor.adicionar(id, em(&cena.destino)).await.is_err());
        permitir(&cena.destino, 0o755);
        std::fs::create_dir(&pasta_final).unwrap();
        std::fs::write(pasta_final.join("trilha.raw"), "da pessoa").unwrap();
        // Vazio pode ser sobra da librqbit: este sai.
        std::fs::write(pasta_final.join("cachoeira.raw"), "").unwrap();
        assert!(cena.motor.retomar(id).await.is_err());

        cena.motor.remover(id, true).await.unwrap();

        let ficou = std::fs::read(pasta_final.join("trilha.raw"));
        assert_eq!(ficou.unwrap(), b"da pessoa");
        assert_eq!(hashes(&pasta_final).len(), 1);
    });
}

/// A tentativa que falhou no meio deixa arquivos vazios da própria librqbit: eles não pedem confirmação.
#[cfg(unix)]
#[test]
fn sobra_vazia_da_tentativa_que_falhou_nao_impede_tentar_de_novo() {
    com_rede(|| async {
        let cena = cenario().await;
        let id = cena.previa.id;
        let presa = cena.destino.join("fotos-da-serra/dia 2");
        std::fs::create_dir_all(&presa).unwrap();
        permitir(&presa, 0o555);
        let resultado = cena.motor.adicionar(id, em(&cena.destino)).await;
        permitir(&presa, 0o755);
        assert!(resultado.is_err());
        let sobras = hashes(&cena.destino);
        assert!(!sobras.is_empty(), "o cenário precisa deixar sobra");

        cena.motor.retomar(id).await.unwrap();
        esperar_estado(&cena.motor, id, Estado::Baixando).await;
    });
}

/// Arquivo esparso de 16 GiB: a conferência demora o bastante para ser pega no meio, sem gastar disco.
#[test]
fn pausar_durante_a_conferencia_mostra_parado_e_retomar_volta_a_verificar() {
    com_rede(|| async {
        const PEDACO_GRANDE: u64 = 16 << 20;
        const PEDACOS: u64 = 1024;
        let cena = cenario().await;
        let nome = "distribuicao-exemplo.iso";
        let mut bytes = format!(
            "d4:infod6:lengthi{}e4:name{}:{nome}12:piece lengthi{PEDACO_GRANDE}e6:pieces{}:",
            PEDACO_GRANDE * PEDACOS,
            nome.len(),
            PEDACOS * 20
        )
        .into_bytes();
        bytes.extend(vec![b'h'; PEDACOS as usize * 20]);
        bytes.extend(b"ee");
        let torrent = cena.destino.parent().unwrap().join("grande.torrent");
        std::fs::write(&torrent, bytes).unwrap();
        let iso = std::fs::File::create(cena.destino.join(nome)).unwrap();
        iso.set_len(PEDACO_GRANDE * PEDACOS).unwrap();

        let motor = &cena.motor;
        let id = motor.previa(Fonte::Arquivo(torrent)).await.unwrap().id;
        let adicao = Adicao {
            usar_existentes: true,
            ..em(&cena.destino)
        };
        motor.adicionar(id, adicao).await.unwrap();
        assert_eq!(resumo(motor, id).estado, Estado::Verificando);
        assert!(motor.escolher_arquivos(id, vec![0]).await.is_err());

        motor.pausar(id).await.unwrap();
        assert_eq!(resumo(motor, id).estado, Estado::Parado);
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        assert_eq!(resumo(motor, id).estado, Estado::Parado);

        motor.retomar(id).await.unwrap();
        esperar(motor, id, "verificando de novo", |retrato| {
            let torrent = &retrato.torrents[0];
            torrent.estado == Estado::Verificando && torrent.baixado > 0
        })
        .await;

        // Cai sem fechar: ao reabrir, a conferência recomeça sozinha.
        drop(cena.motor);
        let motor = loop {
            match tentar_abrir(&cena.estado).await {
                Ok(motor) => break motor,
                Err(_) => tokio::time::sleep(std::time::Duration::from_millis(100)).await,
            }
        };
        assert_eq!(resumo(&motor, id).estado, Estado::Verificando);
        motor.remover(id, true).await.unwrap();
        assert!(hashes(&cena.destino).is_empty());
    });
}

#[test]
fn segunda_instancia_e_recusada_e_o_estado_fica_intacto() {
    com_rede(|| async {
        let cena = cenario().await;
        cena.motor
            .adicionar(cena.previa.id, em(&cena.destino))
            .await
            .unwrap();
        let antes = std::fs::read(cena.estado.join("correnteza.json")).unwrap();
        assert_eq!(
            tentar_abrir(&cena.estado).await.err(),
            Some(Erro::EstadoEmUso)
        );
        assert_eq!(
            std::fs::read(cena.estado.join("correnteza.json")).unwrap(),
            antes
        );
        cena.motor.fechar().await.unwrap();
        assert_eq!(abrir(&cena.estado).await.retrato().torrents.len(), 1);
    });
}

#[test]
fn o_ultimo_retrato_se_le_sem_abrir_o_motor() {
    com_rede(|| async {
        let cena = cenario().await;
        assert_eq!(correnteza_motor::ultimo_retrato(&cena.estado), Ok(None));
        let id = cena.previa.id;
        cena.motor.adicionar(id, em(&cena.destino)).await.unwrap();
        // Com o motor aberto, a lista já está lá: `ultimo_retrato` não pega a trava.
        let aberto = correnteza_motor::ultimo_retrato(&cena.estado)
            .unwrap()
            .unwrap();
        assert_eq!(aberto.torrents[0].id, id);
        esperar_estado(&cena.motor, id, Estado::Baixando).await;
        cena.motor.fechar().await.unwrap();
        let fechado = correnteza_motor::ultimo_retrato(&cena.estado)
            .unwrap()
            .unwrap();
        assert_eq!(fechado.torrents[0].estado, Estado::Baixando);
        assert_eq!((fechado.descida, fechado.torrents[0].pares), (0, 0));
    });
}
