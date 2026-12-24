#![allow(clippy::unwrap_used, reason = "código de teste")]

mod support;

use seedpace_core::{AddOptions, Error, Id, Network, Source, State};
use seedpace_engine::Engine;
use support::*;

#[test]
fn baixa_na_subpasta_do_torrent_e_continua_na_lista_ao_reabrir() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let root = temporaria.path();
        let origem = gerar_arquivos(&root.join("origem"), "fotos-da-serra", 1 << 20);
        let torrent = root.join("fotos.torrent");
        criar_torrent(&origem, &torrent).await;
        let semeador = semear(&root.join("semeador"), &torrent, &root.join("origem")).await;

        let (state, destination) = (root.join("estado"), root.join("destino"));
        std::fs::create_dir(&destination).unwrap();
        let network = Some(Network::local_only(PORTA_CLIENTE));
        let cliente = Engine::abrir(&state, network).await.unwrap();
        let previa = cliente.previa(Source::File(torrent)).await.unwrap();
        assert!(
            hashes(&destination).is_empty(),
            "a prévia não escreve no destino"
        );
        cliente
            .adicionar(previa.id, em(&destination))
            .await
            .unwrap();
        cliente
            .adicionar(previa.id, em(&destination))
            .await
            .unwrap();
        let semeando = |retrato: &seedpace_core::Snapshot| {
            retrato.torrents.len() == 1 && retrato.torrents[0].state == State::Seeding
        };
        esperar(&cliente, previa.id, "semeando", semeando).await;
        assert_eq!(hashes(&destination.join("fotos-da-serra")), hashes(&origem));
        cliente.fechar().await.unwrap();

        let cliente = Engine::abrir(&state, network).await.unwrap();
        esperar(&cliente, previa.id, "semeando depois de reabrir", semeando).await;
        assert_eq!(cliente.retrato().torrents[0].downloaded, previa.total);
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
            destination,
            previa,
            ..
        } = cenario().await;
        let alheio = destination.join("fotos-da-serra/trilha.raw");
        std::fs::create_dir(destination.join("fotos-da-serra")).unwrap();
        std::fs::write(&alheio, "anotações da pessoa").unwrap();
        let antes = hashes(&destination);

        let error = motor
            .adicionar(previa.id, em(&destination))
            .await
            .unwrap_err();

        let existing = vec![alheio];
        assert_eq!(error, Error::DestinationOccupied { existing });
        assert_eq!(hashes(&destination), antes);
        assert!(motor.retrato().torrents.is_empty());
    });
}

#[test]
fn arquivo_maior_e_recusado_mesmo_com_confirmacao() {
    com_rede(|| async {
        let Cenario {
            _temporaria,
            motor,
            destination,
            previa,
            ..
        } = cenario().await;
        let alheio = destination.join("fotos-da-serra/trilha.raw");
        std::fs::create_dir(destination.join("fotos-da-serra")).unwrap();
        std::fs::write(&alheio, vec![7; 300_000]).unwrap();
        let antes = hashes(&destination);

        let adicao = AddOptions {
            use_existing: true,
            ..em(&destination)
        };
        let error = motor.adicionar(previa.id, adicao).await.unwrap_err();

        assert_eq!(error, Error::FileLarger { path: alheio });
        assert_eq!(hashes(&destination), antes);
    });
}

/// A librqbit acrescenta um hash a mais nesse caso, comum em imagem de disco.
#[test]
fn cria_torrent_de_tamanho_multiplo_exato_do_pedaco() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let root = temporaria.path();
        std::fs::create_dir(root.join("origem")).unwrap();
        let iso = root.join("origem/distribuicao-exemplo.iso");
        std::fs::write(&iso, conteudo(1, 3 * PEDACO as usize)).unwrap();
        let torrent = root.join("iso.torrent");
        criar_torrent(&iso, &torrent).await;
        let semeador = semear(&root.join("semeador"), &torrent, &root.join("origem")).await;
        let id = semeador.retrato().torrents[0].id;
        assert_eq!(semeador.detalhe(id).await.unwrap().piece_count, 3);
    });
}

/// Se o arquivo vazio sai por último na leitura da pasta, a librqbit esquece o hash do último pedaço.
#[test]
fn pasta_com_arquivo_vazio_cria_torrent_ou_explica_por_que_nao() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        for name in ["aaa", "mmm", "zzz"] {
            let dir = temporaria.path().join(name);
            std::fs::create_dir(&dir).unwrap();
            std::fs::write(dir.join("trilha.raw"), conteudo(1, 1000)).unwrap();
            std::fs::write(dir.join(name), "").unwrap();
            if let Err(error) = seedpace_engine::criar(&dir, vec![], None).await {
                assert!(error.to_string().contains("arquivo vazio"), "{error}");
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
            destination,
            ..
        } = cenario().await;
        std::fs::write(destination.join("torrent-content"), vec![7; 300_000]).unwrap();
        let antes = hashes(&destination);
        let torrent = destination.parent().unwrap().join("sem-nome.torrent");
        let bytes = b"d4:infod6:lengthi10e12:piece lengthi16384e6:pieces20:hhhhhhhhhhhhhhhhhhhhee";
        std::fs::write(&torrent, bytes).unwrap();

        let resultado = match motor.previa(Source::File(torrent)).await {
            Ok(previa) => motor.adicionar(previa.id, em(&destination)).await,
            Err(error) => Err(error),
        };
        motor.fechar().await.unwrap();

        assert_eq!(hashes(&destination), antes);
        assert!(
            matches!(resultado, Err(Error::InvalidTorrent(_))),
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
            destination,
            previa,
            ..
        } = cenario().await;
        motor.adicionar(previa.id, em(&destination)).await.unwrap();
        // Mesmos nomes, outro tamanho de pedaço: outro info hash.
        let bytes = seedpace_engine::criar(&origem, vec![], Some(PEDACO / 2))
            .await
            .unwrap();
        let torrent = destination.parent().unwrap().join("outro.torrent");
        std::fs::write(&torrent, bytes).unwrap();
        let outro = motor.previa(Source::File(torrent)).await.unwrap();

        let adicao = AddOptions {
            use_existing: true,
            ..em(&destination)
        };
        let error = motor.adicionar(outro.id, adicao).await.unwrap_err();

        assert!(
            matches!(error, Error::DestinationOwned { owner, .. } if owner == previa.id),
            "{error}"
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
            destination,
            previa,
            ..
        } = cenario().await;
        let outra = destination.parent().unwrap().join("outra");
        std::fs::create_dir(&outra).unwrap();
        let so = |indices: &[usize], dir| AddOptions {
            files: Some(indices.to_vec()),
            ..em(dir)
        };
        motor
            .adicionar(previa.id, so(&[0], &destination))
            .await
            .unwrap();

        let diferentes = [
            em(&outra),
            em(&destination),
            so(&[0], &outra),
            so(&[1], &destination),
            so(&[0, 9], &destination),
        ];
        for adicao in diferentes {
            let resultado = motor.adicionar(previa.id, adicao.clone()).await;
            assert!(matches!(resultado, Err(Error::Engine(_))), "{adicao:?}");
        }
        motor
            .adicionar(previa.id, so(&[0], &destination))
            .await
            .unwrap();

        let retrato = motor.retrato();
        assert_eq!(retrato.torrents.len(), 1);
        assert_eq!(retrato.torrents[0].size, previa.files[0].size);
        assert!(hashes(&outra).is_empty());
    });
}

#[test]
fn pedir_todos_os_arquivos_pelo_indice_e_o_mesmo_que_nao_escolher() {
    com_rede(|| async {
        let Cenario {
            _temporaria,
            motor,
            destination,
            previa,
            ..
        } = cenario().await;
        motor.adicionar(previa.id, em(&destination)).await.unwrap();
        let todos = AddOptions {
            files: Some(vec![2, 0, 1, 1]),
            ..em(&destination)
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
            destination,
            previa,
            ..
        } = cenario().await;
        let fora = destination.parent().unwrap().join("fora");
        std::fs::create_dir(&fora).unwrap();
        std::os::unix::fs::symlink(&fora, destination.join("fotos-da-serra")).unwrap();

        let adicao = AddOptions {
            use_existing: true,
            ..em(&destination)
        };
        let error = motor.adicionar(previa.id, adicao).await.unwrap_err();

        assert!(matches!(error, Error::PathRejected { .. }), "{error}");
        assert!(hashes(&fora).is_empty());
    });
}

#[test]
fn pasta_que_nao_existe_e_indice_que_nao_existe_sao_recusados() {
    com_rede(|| async {
        let Cenario {
            _temporaria,
            motor,
            destination,
            previa,
            ..
        } = cenario().await;
        let sumida = em(&destination.join("sumida"));
        let sem_indice = AddOptions {
            files: Some(vec![0, 9]),
            ..em(&destination)
        };
        let sem_escolha = AddOptions {
            files: Some(vec![]),
            ..em(&destination)
        };
        for adicao in [sumida, sem_indice, sem_escolha] {
            assert!(motor.adicionar(previa.id, adicao).await.is_err());
        }
        assert!(hashes(&destination).is_empty());
    });
}

#[test]
fn torrent_acima_de_32_mib_e_recusado() {
    com_rede(|| async {
        let Cenario {
            _temporaria,
            motor,
            destination,
            ..
        } = cenario().await;
        let grande = destination.join("grande.torrent");
        std::fs::File::create(&grande)
            .unwrap()
            .set_len((32 << 20) + 1)
            .unwrap();
        let error = motor.previa(Source::File(grande)).await.unwrap_err();
        assert!(matches!(error, Error::InvalidTorrent(_)), "{error}");
    });
}

#[test]
fn porta_ocupada_volta_como_erro() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let network = Some(Network::local_only(PORTA_TRACKER));
        assert!(Engine::abrir(temporaria.path(), network).await.is_err());
    });
}

#[test]
fn arquivos_iguais_no_destino_com_confirmacao_sao_conferidos_e_semeados() {
    com_rede(|| async {
        let cena = cenario().await;
        let pasta_final = cena.destination.join("fotos-da-serra");
        copiar(&cena.origem, &pasta_final);

        let error = cena
            .motor
            .adicionar(cena.previa.id, em(&cena.destination))
            .await;
        assert!(
            matches!(error, Err(Error::DestinationOccupied { existing }) if existing.len() == 3)
        );
        let adicao = AddOptions {
            use_existing: true,
            ..em(&cena.destination)
        };
        cena.motor.adicionar(cena.previa.id, adicao).await.unwrap();

        esperar_estado(&cena.motor, cena.previa.id, State::Seeding).await;
        assert_eq!(
            resumo(&cena.motor, cena.previa.id).downloaded,
            cena.previa.total
        );
        assert_eq!(hashes(&pasta_final), hashes(&cena.origem));
    });
}

#[test]
fn adicionado_parado_confere_e_fica_parado_ate_retomar() {
    com_rede(|| async {
        let cena = cenario().await;
        let root = cena.destination.parent().unwrap();
        let semeador = semear(&root.join("semeador"), &cena.torrent, &root.join("origem")).await;
        let id = cena.previa.id;
        let adicao = AddOptions {
            stopped: true,
            ..em(&cena.destination)
        };
        cena.motor.adicionar(id, adicao).await.unwrap();
        esperar_estado(&cena.motor, id, State::Stopped).await;
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let stopped = resumo(&cena.motor, id);
        assert_eq!((stopped.state, stopped.downloaded), (State::Stopped, 0));

        cena.motor.retomar(id).await.unwrap();
        esperar_estado(&cena.motor, id, State::Seeding).await;
        cena.motor.pausar(id).await.unwrap();
        assert_eq!(resumo(&cena.motor, id).state, State::Completed);
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn id_que_nao_existe_e_erro_em_toda_acao() {
    com_rede(|| async {
        let motor = cenario().await.motor;
        let id = Id([7; 20]);
        let fora = Err(Error::NotFound(id));
        assert_eq!(motor.pausar(id).await, fora);
        assert_eq!(motor.retomar(id).await, fora);
        assert_eq!(motor.remover(id, true).await, fora);
        assert_eq!(motor.verificar(id).await, fora);
        assert_eq!(motor.mover_na_fila(id, 0).await, fora);
        assert_eq!(motor.detalhe(id).await, Err(Error::NotFound(id)));
        assert_eq!(motor.escolher_arquivos(id, vec![0]).await, fora);
        assert_eq!(motor.adicionar(id, AddOptions::default()).await, fora);
        let previa = motor.previa(Source::Pending(id)).await;
        assert_eq!(previa, Err(Error::NotFound(id)));
    });
}

#[test]
fn escolher_mais_um_arquivo_baixa_o_que_faltava() {
    com_rede(|| async {
        let cena = cenario().await;
        let root = cena.destination.parent().unwrap();
        let semeador = semear(&root.join("semeador"), &cena.torrent, &root.join("origem")).await;
        let (id, motor) = (cena.previa.id, &cena.motor);
        let adicao = AddOptions {
            files: Some(vec![0]),
            ..em(&cena.destination)
        };
        motor.adicionar(id, adicao).await.unwrap();
        esperar_estado(motor, id, State::Seeding).await;
        assert_eq!(resumo(motor, id).size, cena.previa.files[0].size);

        assert!(motor.escolher_arquivos(id, vec![]).await.is_err());
        assert!(motor.escolher_arquivos(id, vec![0, 9]).await.is_err());
        motor.escolher_arquivos(id, vec![0, 1, 2]).await.unwrap();
        esperar(motor, id, "tudo baixado", |retrato| {
            retrato.torrents[0].downloaded == cena.previa.total
                && retrato.torrents[0].state == State::Seeding
        })
        .await;

        assert_eq!(
            hashes(&cena.destination.join("fotos-da-serra")),
            hashes(&cena.origem)
        );
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn remover_apagando_poupa_o_que_ja_existia_e_nao_foi_escolhido() {
    com_rede(|| async {
        let cena = cenario().await;
        let pasta_final = cena.destination.join("fotos-da-serra");
        copiar(&cena.origem, &pasta_final);
        std::fs::write(pasta_final.join("dia 2/diario.txt"), "da pessoa").unwrap();
        let preexisting = &cena.previa.files[1].path;
        let antes = sha256(&pasta_final.join(preexisting));
        let adicao = AddOptions {
            files: Some(vec![0, 2]),
            use_existing: true,
            ..em(&cena.destination)
        };
        cena.motor.adicionar(cena.previa.id, adicao).await.unwrap();
        esperar_estado(&cena.motor, cena.previa.id, State::Seeding).await;

        cena.motor.remover(cena.previa.id, true).await.unwrap();

        assert!(cena.motor.retrato().torrents.is_empty());
        assert_eq!(sha256(&pasta_final.join(preexisting)), antes);
        let mut ficaram: Vec<_> = hashes(&pasta_final)
            .into_iter()
            .map(|(path, _)| path)
            .collect();
        ficaram.retain(|path| path != preexisting);
        assert_eq!(ficaram, [std::path::Path::new("dia 2/diario.txt")]);
        cena.motor.fechar().await.unwrap();
        assert!(abrir(&cena.state).await.retrato().torrents.is_empty());
    });
}

#[test]
fn remover_sem_apagar_deixa_os_arquivos_e_apagando_leva_a_pasta_vazia() {
    com_rede(|| async {
        let cena = cenario().await;
        let root = cena.destination.parent().unwrap();
        let semeador = semear(&root.join("semeador"), &cena.torrent, &root.join("origem")).await;
        let (id, motor) = (cena.previa.id, &cena.motor);
        motor.adicionar(id, em(&cena.destination)).await.unwrap();
        esperar_estado(motor, id, State::Seeding).await;
        motor.remover(id, false).await.unwrap();
        assert!(motor.retrato().torrents.is_empty());
        assert_eq!(
            hashes(&cena.destination.join("fotos-da-serra")),
            hashes(&cena.origem)
        );

        std::fs::remove_dir_all(cena.destination.join("fotos-da-serra")).unwrap();
        motor.previa(Source::File(cena.torrent)).await.unwrap();
        motor.adicionar(id, em(&cena.destination)).await.unwrap();
        esperar_estado(motor, id, State::Seeding).await;
        motor.remover(id, true).await.unwrap();
        assert_eq!(std::fs::read_dir(&cena.destination).unwrap().count(), 0);
        semeador.fechar().await.unwrap();
    });
}

/// O destino de um arquivo solto é a pasta da pessoa: ela nunca é apagada, nem vazia.
#[test]
fn remover_apagando_arquivo_solto_mantem_a_pasta_escolhida() {
    com_rede(|| async {
        let cena = cenario().await;
        let solto = cena.origem.join("trilha.raw");
        let torrent = cena.destination.parent().unwrap().join("solto.torrent");
        criar_torrent(&solto, &torrent).await;
        let id = cena.motor.previa(Source::File(torrent)).await.unwrap().id;
        cena.motor
            .adicionar(id, em(&cena.destination))
            .await
            .unwrap();
        esperar_estado(&cena.motor, id, State::Downloading).await;
        cena.motor.remover(id, true).await.unwrap();
        assert_eq!(std::fs::read_dir(&cena.destination).unwrap().count(), 0);
    });
}

#[cfg(unix)]
fn permitir(dir: &std::path::Path, modo: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(modo)).unwrap();
}

#[cfg(unix)]
#[test]
fn arquivo_que_nao_pode_ser_apagado_volta_na_lista_e_continua_no_disco() {
    com_rede(|| async {
        let cena = cenario().await;
        let pasta_final = cena.destination.join("fotos-da-serra");
        copiar(&cena.origem, &pasta_final);
        let adicao = AddOptions {
            use_existing: true,
            ..em(&cena.destination)
        };
        cena.motor.adicionar(cena.previa.id, adicao).await.unwrap();
        esperar_estado(&cena.motor, cena.previa.id, State::Seeding).await;
        let preso = pasta_final.join("dia 2/mirante.raw");
        let antes = sha256(&preso);
        permitir(&pasta_final.join("dia 2"), 0o555);

        let error = cena.motor.remover(cena.previa.id, true).await.unwrap_err();
        permitir(&pasta_final.join("dia 2"), 0o755);

        let Error::NotDeleted { remaining } = error else {
            panic!("{error}")
        };
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].0, preso);
        assert!(!remaining[0].1.is_empty());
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
        let pasta_final = cena.destination.join("fotos-da-serra");
        copiar(&cena.origem, &pasta_final);
        let adicao = AddOptions {
            use_existing: true,
            ..em(&cena.destination)
        };
        cena.motor.adicionar(cena.previa.id, adicao).await.unwrap();
        esperar_estado(&cena.motor, cena.previa.id, State::Seeding).await;
        let fora = cena.destination.parent().unwrap().join("fora");
        std::fs::rename(pasta_final.join("dia 2"), &fora).unwrap();
        std::os::unix::fs::symlink(&fora, pasta_final.join("dia 2")).unwrap();
        let antes = hashes(&fora);

        let error = cena.motor.remover(cena.previa.id, true).await.unwrap_err();

        assert!(matches!(error, Error::NotDeleted { remaining } if remaining.len() == 1));
        assert_eq!(hashes(&fora), antes);
    });
}

#[cfg(unix)]
#[test]
fn pasta_sem_permissao_deixa_com_erro_sem_derrubar_os_outros() {
    com_rede(|| async {
        let cena = cenario().await;
        let root = cena.destination.parent().unwrap();
        let outra_origem = gerar_arquivos(&root.join("origem"), "disco-ao-vivo-flac", 50_000);
        let outro = root.join("disco.torrent");
        criar_torrent(&outra_origem, &outro).await;
        let outro = cena.motor.previa(Source::File(outro)).await.unwrap().id;
        let livre = root.join("livre");
        std::fs::create_dir(&livre).unwrap();
        cena.motor.adicionar(outro, em(&livre)).await.unwrap();

        permitir(&cena.destination, 0o555);
        let id = cena.previa.id;
        let resultado = cena.motor.adicionar(id, em(&cena.destination)).await;
        assert!(matches!(resultado, Err(Error::Engine(_))), "{resultado:?}");
        let com_erro = resumo(&cena.motor, id);
        assert_eq!(com_erro.state, State::Failed);
        assert!(com_erro.error.is_some());
        esperar_estado(&cena.motor, outro, State::Downloading).await;
        assert!(cena.motor.retomar(id).await.is_err());

        permitir(&cena.destination, 0o755);
        cena.motor.retomar(id).await.unwrap();
        esperar_estado(&cena.motor, id, State::Downloading).await;
    });
}

/// A librqbit nunca aceitou o torrent: o que apareceu na pasta depois é da pessoa.
#[cfg(unix)]
#[test]
fn tentar_de_novo_nao_escreve_em_arquivo_que_a_pessoa_pos_depois_sem_confirmar() {
    com_rede(|| async {
        let mut cena = cenario().await;
        let root = cena.destination.parent().unwrap().to_owned();
        let id = cena.previa.id;
        let da_pessoa = cena.destination.join("fotos-da-serra/trilha.raw");
        let sem_a_trilha = cena.previa.files.iter();
        let sem_a_trilha: Vec<_> = sem_a_trilha
            .filter(|arquivo| arquivo.path != std::path::Path::new("trilha.raw"))
            .map(|arquivo| arquivo.index)
            .collect();
        let pedido = |use_existing| AddOptions {
            files: Some(sem_a_trilha.clone()),
            use_existing,
            ..em(&cena.destination)
        };
        permitir(&cena.destination, 0o555);
        assert!(cena.motor.adicionar(id, pedido(false)).await.is_err());
        permitir(&cena.destination, 0o755);
        std::fs::create_dir(cena.destination.join("fotos-da-serra")).unwrap();
        std::fs::write(&da_pessoa, "da pessoa").unwrap();
        let semeador = semear(&root.join("semeador"), &cena.torrent, &root.join("origem")).await;

        let recusa = Err(Error::DestinationOccupied {
            existing: vec![da_pessoa.clone()],
        });
        assert_eq!(cena.motor.retomar(id).await, recusa);
        assert_eq!(cena.motor.verificar(id).await, recusa);
        assert_eq!(cena.motor.adicionar(id, pedido(false)).await, recusa);
        cena.motor.fechar().await.unwrap();
        cena.motor = abrir(&cena.state).await;
        assert_eq!(resumo(&cena.motor, id).state, State::Failed);
        assert_eq!(std::fs::read(&da_pessoa).unwrap(), b"da pessoa");

        // O mesmo pedido com a confirmação segue, e o arquivo passa a contar como já existente.
        cena.motor.adicionar(id, pedido(true)).await.unwrap();
        esperar_estado(&cena.motor, id, State::Seeding).await;
        cena.motor.remover(id, true).await.unwrap();
        let ficaram = hashes(&cena.destination);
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
        let pasta_final = cena.destination.join("fotos-da-serra");
        permitir(&cena.destination, 0o555);
        assert!(
            cena.motor
                .adicionar(id, em(&cena.destination))
                .await
                .is_err()
        );
        permitir(&cena.destination, 0o755);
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
        let presa = cena.destination.join("fotos-da-serra/dia 2");
        std::fs::create_dir_all(&presa).unwrap();
        permitir(&presa, 0o555);
        let resultado = cena.motor.adicionar(id, em(&cena.destination)).await;
        permitir(&presa, 0o755);
        assert!(resultado.is_err());
        let sobras = hashes(&cena.destination);
        assert!(!sobras.is_empty(), "o cenário precisa deixar sobra");

        cena.motor.retomar(id).await.unwrap();
        esperar_estado(&cena.motor, id, State::Downloading).await;
    });
}

/// Arquivo esparso de 16 GiB: a conferência demora o bastante para ser pega no meio, sem gastar disco.
#[test]
fn pausar_durante_a_conferencia_mostra_parado_e_retomar_volta_a_verificar() {
    com_rede(|| async {
        const PEDACO_GRANDE: u64 = 16 << 20;
        const PEDACOS: u64 = 1024;
        let cena = cenario().await;
        let name = "distribuicao-exemplo.iso";
        let mut bytes = format!(
            "d4:infod6:lengthi{}e4:name{}:{name}12:piece lengthi{PEDACO_GRANDE}e6:pieces{}:",
            PEDACO_GRANDE * PEDACOS,
            name.len(),
            PEDACOS * 20
        )
        .into_bytes();
        bytes.extend(vec![b'h'; PEDACOS as usize * 20]);
        bytes.extend(b"ee");
        let torrent = cena.destination.parent().unwrap().join("grande.torrent");
        std::fs::write(&torrent, bytes).unwrap();
        let iso = std::fs::File::create(cena.destination.join(name)).unwrap();
        iso.set_len(PEDACO_GRANDE * PEDACOS).unwrap();

        let motor = &cena.motor;
        let id = motor.previa(Source::File(torrent)).await.unwrap().id;
        let adicao = AddOptions {
            use_existing: true,
            ..em(&cena.destination)
        };
        motor.adicionar(id, adicao).await.unwrap();
        assert_eq!(resumo(motor, id).state, State::Verifying);
        assert!(motor.escolher_arquivos(id, vec![0]).await.is_err());

        motor.pausar(id).await.unwrap();
        assert_eq!(resumo(motor, id).state, State::Stopped);
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        assert_eq!(resumo(motor, id).state, State::Stopped);

        motor.retomar(id).await.unwrap();
        esperar(motor, id, "verificando de novo", |retrato| {
            let torrent = &retrato.torrents[0];
            torrent.state == State::Verifying && torrent.downloaded > 0
        })
        .await;

        // Cai sem fechar: ao reabrir, a conferência recomeça sozinha.
        drop(cena.motor);
        let motor = loop {
            match tentar_abrir(&cena.state).await {
                Ok(motor) => break motor,
                Err(_) => tokio::time::sleep(std::time::Duration::from_millis(100)).await,
            }
        };
        assert_eq!(resumo(&motor, id).state, State::Verifying);
        motor.remover(id, true).await.unwrap();
        assert!(hashes(&cena.destination).is_empty());
    });
}

#[test]
fn segunda_instancia_e_recusada_e_o_estado_fica_intacto() {
    com_rede(|| async {
        let cena = cenario().await;
        cena.motor
            .adicionar(cena.previa.id, em(&cena.destination))
            .await
            .unwrap();
        let antes = std::fs::read(cena.state.join("correnteza.json")).unwrap();
        assert_eq!(
            tentar_abrir(&cena.state).await.err(),
            Some(Error::StateInUse)
        );
        assert_eq!(
            std::fs::read(cena.state.join("correnteza.json")).unwrap(),
            antes
        );
        cena.motor.fechar().await.unwrap();
        assert_eq!(abrir(&cena.state).await.retrato().torrents.len(), 1);
    });
}

#[test]
fn o_ultimo_retrato_se_le_sem_abrir_o_motor() {
    com_rede(|| async {
        let cena = cenario().await;
        assert_eq!(seedpace_engine::ultimo_retrato(&cena.state), Ok(None));
        let id = cena.previa.id;
        cena.motor
            .adicionar(id, em(&cena.destination))
            .await
            .unwrap();
        // Com o motor aberto, a lista já está lá: `ultimo_retrato` não pega a trava.
        let aberto = seedpace_engine::ultimo_retrato(&cena.state)
            .unwrap()
            .unwrap();
        assert_eq!(aberto.torrents[0].id, id);
        esperar_estado(&cena.motor, id, State::Downloading).await;
        cena.motor.fechar().await.unwrap();
        let fechado = seedpace_engine::ultimo_retrato(&cena.state)
            .unwrap()
            .unwrap();
        assert_eq!(fechado.torrents[0].state, State::Downloading);
        assert_eq!((fechado.down_rate, fechado.torrents[0].peers), (0, 0));
    });
}
