#![allow(clippy::unwrap_used, reason = "código de teste")]

mod support;

use seedpace_core::{AddOptions, Error, Id, Network, Source, State};
use seedpace_engine::Engine;
use support::*;

#[test]
fn baixa_na_subpasta_do_torrent_e_continua_na_lista_ao_reabrir() {
    with_network(|| async {
        let temp = temp_dir();
        let root = temp.path();
        let origin = generate_files(&root.join("origem"), "fotos-da-serra", 1 << 20);
        let torrent = root.join("fotos.torrent");
        make_torrent(&origin, &torrent).await;
        let seeder = start_seeder(&root.join("semeador"), &torrent, &root.join("origem")).await;

        let (state, destination) = (root.join("estado"), root.join("destino"));
        std::fs::create_dir(&destination).unwrap();
        let network = Some(Network::local_only(CLIENT_PORT));
        let client = Engine::open(&state, network).await.unwrap();
        let preview = client.preview(Source::File(torrent)).await.unwrap();
        assert!(
            hashes(&destination).is_empty(),
            "a prévia não escreve no destino"
        );
        client.add(preview.id, to_dir(&destination)).await.unwrap();
        client.add(preview.id, to_dir(&destination)).await.unwrap();
        let seeding = |snapshot: &seedpace_core::Snapshot| {
            snapshot.torrents.len() == 1 && snapshot.torrents[0].state == State::Seeding
        };
        wait_for(&client, preview.id, "semeando", seeding).await;
        assert_eq!(hashes(&destination.join("fotos-da-serra")), hashes(&origin));
        client.close().await.unwrap();

        let client = Engine::open(&state, network).await.unwrap();
        wait_for(&client, preview.id, "semeando depois de reabrir", seeding).await;
        assert_eq!(client.snapshot().torrents[0].downloaded, preview.total);
        client.close().await.unwrap();
        seeder.close().await.unwrap();
    });
}

#[test]
fn arquivo_alheio_de_mesmo_nome_e_recusado_e_fica_igual() {
    with_network(|| async {
        let Scenario {
            _temp,
            engine,
            destination,
            preview,
            ..
        } = scenario().await;
        let foreign = destination.join("fotos-da-serra/trilha.raw");
        std::fs::create_dir(destination.join("fotos-da-serra")).unwrap();
        std::fs::write(&foreign, "anotações da pessoa").unwrap();
        let before = hashes(&destination);

        let error = engine
            .add(preview.id, to_dir(&destination))
            .await
            .unwrap_err();

        let existing = vec![foreign];
        assert_eq!(error, Error::DestinationOccupied { existing });
        assert_eq!(hashes(&destination), before);
        assert!(engine.snapshot().torrents.is_empty());
    });
}

#[test]
fn arquivo_maior_e_recusado_mesmo_com_confirmacao() {
    with_network(|| async {
        let Scenario {
            _temp,
            engine,
            destination,
            preview,
            ..
        } = scenario().await;
        let foreign = destination.join("fotos-da-serra/trilha.raw");
        std::fs::create_dir(destination.join("fotos-da-serra")).unwrap();
        std::fs::write(&foreign, vec![7; 300_000]).unwrap();
        let before = hashes(&destination);

        let add_options = AddOptions {
            use_existing: true,
            ..to_dir(&destination)
        };
        let error = engine.add(preview.id, add_options).await.unwrap_err();

        assert_eq!(error, Error::FileLarger { path: foreign });
        assert_eq!(hashes(&destination), before);
    });
}

/// A librqbit acrescenta um hash a mais nesse caso, comum em imagem de disco.
#[test]
fn cria_torrent_de_tamanho_multiplo_exato_do_pedaco() {
    with_network(|| async {
        let temp = temp_dir();
        let root = temp.path();
        std::fs::create_dir(root.join("origem")).unwrap();
        let iso = root.join("origem/distribuicao-exemplo.iso");
        std::fs::write(&iso, content(1, 3 * PIECE as usize)).unwrap();
        let torrent = root.join("iso.torrent");
        make_torrent(&iso, &torrent).await;
        let seeder = start_seeder(&root.join("semeador"), &torrent, &root.join("origem")).await;
        let id = seeder.snapshot().torrents[0].id;
        assert_eq!(seeder.details(id).await.unwrap().piece_count, 3);
    });
}

/// Se o arquivo vazio sai por último na leitura da pasta, a librqbit esquece o hash do último pedaço.
#[test]
fn pasta_com_arquivo_vazio_cria_torrent_ou_explica_por_que_nao() {
    with_network(|| async {
        let temp = temp_dir();
        for name in ["aaa", "mmm", "zzz"] {
            let dir = temp.path().join(name);
            std::fs::create_dir(&dir).unwrap();
            std::fs::write(dir.join("trilha.raw"), content(1, 1000)).unwrap();
            std::fs::write(dir.join(name), "").unwrap();
            if let Err(error) = seedpace_engine::create(&dir, vec![], None).await {
                assert!(error.to_string().contains("arquivo vazio"), "{error}");
            }
        }
    });
}

/// Sem `name`, a librqbit grava em `torrent-content`.
#[test]
fn torrent_solto_sem_nome_nao_toca_no_arquivo_da_pessoa() {
    with_network(|| async {
        let Scenario {
            _temp,
            engine,
            destination,
            ..
        } = scenario().await;
        std::fs::write(destination.join("torrent-content"), vec![7; 300_000]).unwrap();
        let before = hashes(&destination);
        let torrent = destination.parent().unwrap().join("sem-nome.torrent");
        let bytes = b"d4:infod6:lengthi10e12:piece lengthi16384e6:pieces20:hhhhhhhhhhhhhhhhhhhhee";
        std::fs::write(&torrent, bytes).unwrap();

        let result = match engine.preview(Source::File(torrent)).await {
            Ok(preview) => engine.add(preview.id, to_dir(&destination)).await,
            Err(error) => Err(error),
        };
        engine.close().await.unwrap();

        assert_eq!(hashes(&destination), before);
        assert!(
            matches!(result, Err(Error::InvalidTorrent(_))),
            "{result:?}"
        );
    });
}

#[test]
fn destino_de_outro_torrent_da_lista_e_recusado() {
    with_network(|| async {
        let Scenario {
            _temp,
            engine,
            origin,
            destination,
            preview,
            ..
        } = scenario().await;
        engine.add(preview.id, to_dir(&destination)).await.unwrap();
        // Mesmos nomes, outro tamanho de pedaço: outro info hash.
        let bytes = seedpace_engine::create(&origin, vec![], Some(PIECE / 2))
            .await
            .unwrap();
        let torrent = destination.parent().unwrap().join("outro.torrent");
        std::fs::write(&torrent, bytes).unwrap();
        let other = engine.preview(Source::File(torrent)).await.unwrap();

        let add_options = AddOptions {
            use_existing: true,
            ..to_dir(&destination)
        };
        let error = engine.add(other.id, add_options).await.unwrap_err();

        assert!(
            matches!(error, Error::DestinationOwned { owner, .. } if owner == preview.id),
            "{error}"
        );
    });
}

/// Dizer Ok aqui faria o CLI sair com 0 sem baixar o que a pessoa pediu.
#[test]
fn torrent_da_lista_com_outra_pasta_ou_outros_arquivos_e_recusado() {
    with_network(|| async {
        let Scenario {
            _temp,
            engine,
            destination,
            preview,
            ..
        } = scenario().await;
        let other = destination.parent().unwrap().join("outra");
        std::fs::create_dir(&other).unwrap();
        let only = |indices: &[usize], dir| AddOptions {
            files: Some(indices.to_vec()),
            ..to_dir(dir)
        };
        engine
            .add(preview.id, only(&[0], &destination))
            .await
            .unwrap();

        let different = [
            to_dir(&other),
            to_dir(&destination),
            only(&[0], &other),
            only(&[1], &destination),
            only(&[0, 9], &destination),
        ];
        for add_options in different {
            let result = engine.add(preview.id, add_options.clone()).await;
            assert!(matches!(result, Err(Error::Engine(_))), "{add_options:?}");
        }
        engine
            .add(preview.id, only(&[0], &destination))
            .await
            .unwrap();

        let snapshot = engine.snapshot();
        assert_eq!(snapshot.torrents.len(), 1);
        assert_eq!(snapshot.torrents[0].size, preview.files[0].size);
        assert!(hashes(&other).is_empty());
    });
}

#[test]
fn pedir_todos_os_arquivos_pelo_indice_e_o_mesmo_que_nao_escolher() {
    with_network(|| async {
        let Scenario {
            _temp,
            engine,
            destination,
            preview,
            ..
        } = scenario().await;
        engine.add(preview.id, to_dir(&destination)).await.unwrap();
        let all = AddOptions {
            files: Some(vec![2, 0, 1, 1]),
            ..to_dir(&destination)
        };
        engine.add(preview.id, all).await.unwrap();
        assert_eq!(engine.snapshot().torrents.len(), 1);
    });
}

#[cfg(unix)]
#[test]
fn link_simbolico_para_fora_da_pasta_e_recusado() {
    with_network(|| async {
        let Scenario {
            _temp,
            engine,
            destination,
            preview,
            ..
        } = scenario().await;
        let outside = destination.parent().unwrap().join("fora");
        std::fs::create_dir(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, destination.join("fotos-da-serra")).unwrap();

        let add_options = AddOptions {
            use_existing: true,
            ..to_dir(&destination)
        };
        let error = engine.add(preview.id, add_options).await.unwrap_err();

        assert!(matches!(error, Error::PathRejected { .. }), "{error}");
        assert!(hashes(&outside).is_empty());
    });
}

#[test]
fn pasta_que_nao_existe_e_indice_que_nao_existe_sao_recusados() {
    with_network(|| async {
        let Scenario {
            _temp,
            engine,
            destination,
            preview,
            ..
        } = scenario().await;
        let missing = to_dir(&destination.join("sumida"));
        let bad_index = AddOptions {
            files: Some(vec![0, 9]),
            ..to_dir(&destination)
        };
        let no_selection = AddOptions {
            files: Some(vec![]),
            ..to_dir(&destination)
        };
        for add_options in [missing, bad_index, no_selection] {
            assert!(engine.add(preview.id, add_options).await.is_err());
        }
        assert!(hashes(&destination).is_empty());
    });
}

#[test]
fn torrent_acima_de_32_mib_e_recusado() {
    with_network(|| async {
        let Scenario {
            _temp,
            engine,
            destination,
            ..
        } = scenario().await;
        let big = destination.join("grande.torrent");
        std::fs::File::create(&big)
            .unwrap()
            .set_len((32 << 20) + 1)
            .unwrap();
        let error = engine.preview(Source::File(big)).await.unwrap_err();
        assert!(matches!(error, Error::InvalidTorrent(_)), "{error}");
    });
}

#[test]
fn porta_ocupada_volta_como_erro() {
    with_network(|| async {
        let temp = temp_dir();
        let network = Some(Network::local_only(TRACKER_PORT));
        assert!(Engine::open(temp.path(), network).await.is_err());
    });
}

#[test]
fn arquivos_iguais_no_destino_com_confirmacao_sao_conferidos_e_semeados() {
    with_network(|| async {
        let scene = scenario().await;
        let final_dir = scene.destination.join("fotos-da-serra");
        copy_dir(&scene.origin, &final_dir);

        let error = scene
            .engine
            .add(scene.preview.id, to_dir(&scene.destination))
            .await;
        assert!(
            matches!(error, Err(Error::DestinationOccupied { existing }) if existing.len() == 3)
        );
        let add_options = AddOptions {
            use_existing: true,
            ..to_dir(&scene.destination)
        };
        scene
            .engine
            .add(scene.preview.id, add_options)
            .await
            .unwrap();

        wait_for_state(&scene.engine, scene.preview.id, State::Seeding).await;
        assert_eq!(
            summary(&scene.engine, scene.preview.id).downloaded,
            scene.preview.total
        );
        assert_eq!(hashes(&final_dir), hashes(&scene.origin));
    });
}

#[test]
fn adicionado_parado_confere_e_fica_parado_ate_retomar() {
    with_network(|| async {
        let scene = scenario().await;
        let root = scene.destination.parent().unwrap();
        let seeder =
            start_seeder(&root.join("semeador"), &scene.torrent, &root.join("origem")).await;
        let id = scene.preview.id;
        let add_options = AddOptions {
            stopped: true,
            ..to_dir(&scene.destination)
        };
        scene.engine.add(id, add_options).await.unwrap();
        wait_for_state(&scene.engine, id, State::Stopped).await;
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let stopped = summary(&scene.engine, id);
        assert_eq!((stopped.state, stopped.downloaded), (State::Stopped, 0));

        scene.engine.resume(id).await.unwrap();
        wait_for_state(&scene.engine, id, State::Seeding).await;
        scene.engine.pause(id).await.unwrap();
        assert_eq!(summary(&scene.engine, id).state, State::Completed);
        seeder.close().await.unwrap();
    });
}

#[test]
fn id_que_nao_existe_e_erro_em_toda_acao() {
    with_network(|| async {
        let engine = scenario().await.engine;
        let id = Id([7; 20]);
        let outside = Err(Error::NotFound(id));
        assert_eq!(engine.pause(id).await, outside);
        assert_eq!(engine.resume(id).await, outside);
        assert_eq!(engine.remove(id, true).await, outside);
        assert_eq!(engine.verify(id).await, outside);
        assert_eq!(engine.move_in_queue(id, 0).await, outside);
        assert_eq!(engine.details(id).await, Err(Error::NotFound(id)));
        assert_eq!(engine.select_files(id, vec![0]).await, outside);
        assert_eq!(engine.add(id, AddOptions::default()).await, outside);
        let preview = engine.preview(Source::Pending(id)).await;
        assert_eq!(preview, Err(Error::NotFound(id)));
    });
}

#[test]
fn escolher_mais_um_arquivo_baixa_o_que_faltava() {
    with_network(|| async {
        let scene = scenario().await;
        let root = scene.destination.parent().unwrap();
        let seeder =
            start_seeder(&root.join("semeador"), &scene.torrent, &root.join("origem")).await;
        let (id, engine) = (scene.preview.id, &scene.engine);
        let add_options = AddOptions {
            files: Some(vec![0]),
            ..to_dir(&scene.destination)
        };
        engine.add(id, add_options).await.unwrap();
        wait_for_state(engine, id, State::Seeding).await;
        assert_eq!(summary(engine, id).size, scene.preview.files[0].size);

        assert!(engine.select_files(id, vec![]).await.is_err());
        assert!(engine.select_files(id, vec![0, 9]).await.is_err());
        engine.select_files(id, vec![0, 1, 2]).await.unwrap();
        wait_for(engine, id, "tudo baixado", |snapshot| {
            snapshot.torrents[0].downloaded == scene.preview.total
                && snapshot.torrents[0].state == State::Seeding
        })
        .await;

        assert_eq!(
            hashes(&scene.destination.join("fotos-da-serra")),
            hashes(&scene.origin)
        );
        seeder.close().await.unwrap();
    });
}

#[test]
fn remover_apagando_poupa_o_que_ja_existia_e_nao_foi_escolhido() {
    with_network(|| async {
        let scene = scenario().await;
        let final_dir = scene.destination.join("fotos-da-serra");
        copy_dir(&scene.origin, &final_dir);
        std::fs::write(final_dir.join("dia 2/diario.txt"), "da pessoa").unwrap();
        let preexisting = &scene.preview.files[1].path;
        let before = sha256(&final_dir.join(preexisting));
        let add_options = AddOptions {
            files: Some(vec![0, 2]),
            use_existing: true,
            ..to_dir(&scene.destination)
        };
        scene
            .engine
            .add(scene.preview.id, add_options)
            .await
            .unwrap();
        wait_for_state(&scene.engine, scene.preview.id, State::Seeding).await;

        scene.engine.remove(scene.preview.id, true).await.unwrap();

        assert!(scene.engine.snapshot().torrents.is_empty());
        assert_eq!(sha256(&final_dir.join(preexisting)), before);
        let mut kept: Vec<_> = hashes(&final_dir)
            .into_iter()
            .map(|(path, _)| path)
            .collect();
        kept.retain(|path| path != preexisting);
        assert_eq!(kept, [std::path::Path::new("dia 2/diario.txt")]);
        scene.engine.close().await.unwrap();
        assert!(open(&scene.state).await.snapshot().torrents.is_empty());
    });
}

#[test]
fn remover_sem_apagar_deixa_os_arquivos_e_apagando_leva_a_pasta_vazia() {
    with_network(|| async {
        let scene = scenario().await;
        let root = scene.destination.parent().unwrap();
        let seeder =
            start_seeder(&root.join("semeador"), &scene.torrent, &root.join("origem")).await;
        let (id, engine) = (scene.preview.id, &scene.engine);
        engine.add(id, to_dir(&scene.destination)).await.unwrap();
        wait_for_state(engine, id, State::Seeding).await;
        engine.remove(id, false).await.unwrap();
        assert!(engine.snapshot().torrents.is_empty());
        assert_eq!(
            hashes(&scene.destination.join("fotos-da-serra")),
            hashes(&scene.origin)
        );

        std::fs::remove_dir_all(scene.destination.join("fotos-da-serra")).unwrap();
        engine.preview(Source::File(scene.torrent)).await.unwrap();
        engine.add(id, to_dir(&scene.destination)).await.unwrap();
        wait_for_state(engine, id, State::Seeding).await;
        engine.remove(id, true).await.unwrap();
        assert_eq!(std::fs::read_dir(&scene.destination).unwrap().count(), 0);
        seeder.close().await.unwrap();
    });
}

/// O destino de um arquivo solto é a pasta da pessoa: ela nunca é apagada, nem vazia.
#[test]
fn remover_apagando_arquivo_solto_mantem_a_pasta_escolhida() {
    with_network(|| async {
        let scene = scenario().await;
        let single = scene.origin.join("trilha.raw");
        let torrent = scene.destination.parent().unwrap().join("solto.torrent");
        make_torrent(&single, &torrent).await;
        let id = scene
            .engine
            .preview(Source::File(torrent))
            .await
            .unwrap()
            .id;
        scene
            .engine
            .add(id, to_dir(&scene.destination))
            .await
            .unwrap();
        wait_for_state(&scene.engine, id, State::Downloading).await;
        scene.engine.remove(id, true).await.unwrap();
        assert_eq!(std::fs::read_dir(&scene.destination).unwrap().count(), 0);
    });
}

#[cfg(unix)]
fn set_mode(dir: &std::path::Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(unix)]
#[test]
fn arquivo_que_nao_pode_ser_apagado_volta_na_lista_e_continua_no_disco() {
    with_network(|| async {
        let scene = scenario().await;
        let final_dir = scene.destination.join("fotos-da-serra");
        copy_dir(&scene.origin, &final_dir);
        let add_options = AddOptions {
            use_existing: true,
            ..to_dir(&scene.destination)
        };
        scene
            .engine
            .add(scene.preview.id, add_options)
            .await
            .unwrap();
        wait_for_state(&scene.engine, scene.preview.id, State::Seeding).await;
        let locked = final_dir.join("dia 2/mirante.raw");
        let before = sha256(&locked);
        set_mode(&final_dir.join("dia 2"), 0o555);

        let error = scene
            .engine
            .remove(scene.preview.id, true)
            .await
            .unwrap_err();
        set_mode(&final_dir.join("dia 2"), 0o755);

        let Error::NotDeleted { remaining } = error else {
            panic!("{error}")
        };
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].0, locked);
        assert!(!remaining[0].1.is_empty());
        assert_eq!(sha256(&locked), before);
        assert!(!final_dir.join("trilha.raw").exists());
        assert!(scene.engine.snapshot().torrents.is_empty());
    });
}

/// A pasta virou um link para fora depois que o torrent entrou na lista.
#[cfg(unix)]
#[test]
fn remover_apagando_nao_segue_link_para_fora() {
    with_network(|| async {
        let scene = scenario().await;
        let final_dir = scene.destination.join("fotos-da-serra");
        copy_dir(&scene.origin, &final_dir);
        let add_options = AddOptions {
            use_existing: true,
            ..to_dir(&scene.destination)
        };
        scene
            .engine
            .add(scene.preview.id, add_options)
            .await
            .unwrap();
        wait_for_state(&scene.engine, scene.preview.id, State::Seeding).await;
        let outside = scene.destination.parent().unwrap().join("fora");
        std::fs::rename(final_dir.join("dia 2"), &outside).unwrap();
        std::os::unix::fs::symlink(&outside, final_dir.join("dia 2")).unwrap();
        let before = hashes(&outside);

        let error = scene
            .engine
            .remove(scene.preview.id, true)
            .await
            .unwrap_err();

        assert!(matches!(error, Error::NotDeleted { remaining } if remaining.len() == 1));
        assert_eq!(hashes(&outside), before);
    });
}

#[cfg(unix)]
#[test]
fn pasta_sem_permissao_deixa_com_erro_sem_derrubar_os_outros() {
    with_network(|| async {
        let scene = scenario().await;
        let root = scene.destination.parent().unwrap();
        let other_origin = generate_files(&root.join("origem"), "disco-ao-vivo-flac", 50_000);
        let other = root.join("disco.torrent");
        make_torrent(&other_origin, &other).await;
        let other = scene.engine.preview(Source::File(other)).await.unwrap().id;
        let free = root.join("livre");
        std::fs::create_dir(&free).unwrap();
        scene.engine.add(other, to_dir(&free)).await.unwrap();

        set_mode(&scene.destination, 0o555);
        let id = scene.preview.id;
        let result = scene.engine.add(id, to_dir(&scene.destination)).await;
        assert!(matches!(result, Err(Error::Engine(_))), "{result:?}");
        let failed = summary(&scene.engine, id);
        assert_eq!(failed.state, State::Failed);
        assert!(failed.error.is_some());
        wait_for_state(&scene.engine, other, State::Downloading).await;
        assert!(scene.engine.resume(id).await.is_err());

        set_mode(&scene.destination, 0o755);
        scene.engine.resume(id).await.unwrap();
        wait_for_state(&scene.engine, id, State::Downloading).await;
    });
}

/// A librqbit nunca aceitou o torrent: o que apareceu na pasta depois é da pessoa.
#[cfg(unix)]
#[test]
fn tentar_de_novo_nao_escreve_em_arquivo_que_a_pessoa_pos_depois_sem_confirmar() {
    with_network(|| async {
        let mut scene = scenario().await;
        let root = scene.destination.parent().unwrap().to_owned();
        let id = scene.preview.id;
        let users_file = scene.destination.join("fotos-da-serra/trilha.raw");
        let without_trail = scene.preview.files.iter();
        let without_trail: Vec<_> = without_trail
            .filter(|file| file.path != std::path::Path::new("trilha.raw"))
            .map(|file| file.index)
            .collect();
        let request = |use_existing| AddOptions {
            files: Some(without_trail.clone()),
            use_existing,
            ..to_dir(&scene.destination)
        };
        set_mode(&scene.destination, 0o555);
        assert!(scene.engine.add(id, request(false)).await.is_err());
        set_mode(&scene.destination, 0o755);
        std::fs::create_dir(scene.destination.join("fotos-da-serra")).unwrap();
        std::fs::write(&users_file, "da pessoa").unwrap();
        let seeder =
            start_seeder(&root.join("semeador"), &scene.torrent, &root.join("origem")).await;

        let rejection = Err(Error::DestinationOccupied {
            existing: vec![users_file.clone()],
        });
        assert_eq!(scene.engine.resume(id).await, rejection);
        assert_eq!(scene.engine.verify(id).await, rejection);
        assert_eq!(scene.engine.add(id, request(false)).await, rejection);
        scene.engine.close().await.unwrap();
        scene.engine = open(&scene.state).await;
        assert_eq!(summary(&scene.engine, id).state, State::Failed);
        assert_eq!(std::fs::read(&users_file).unwrap(), b"da pessoa");

        // O mesmo pedido com a confirmação segue, e o arquivo passa a contar como já existente.
        scene.engine.add(id, request(true)).await.unwrap();
        wait_for_state(&scene.engine, id, State::Seeding).await;
        scene.engine.remove(id, true).await.unwrap();
        let kept = hashes(&scene.destination);
        assert_eq!(kept.len(), 1);
        assert!(users_file.exists());
        seeder.close().await.unwrap();
    });
}

#[cfg(unix)]
#[test]
fn remover_apagando_poupa_arquivo_nao_confirmado_de_torrent_que_nunca_foi_aceito() {
    with_network(|| async {
        let scene = scenario().await;
        let id = scene.preview.id;
        let final_dir = scene.destination.join("fotos-da-serra");
        set_mode(&scene.destination, 0o555);
        assert!(
            scene
                .engine
                .add(id, to_dir(&scene.destination))
                .await
                .is_err()
        );
        set_mode(&scene.destination, 0o755);
        std::fs::create_dir(&final_dir).unwrap();
        std::fs::write(final_dir.join("trilha.raw"), "da pessoa").unwrap();
        // Vazio pode ser sobra da librqbit: este sai.
        std::fs::write(final_dir.join("cachoeira.raw"), "").unwrap();
        assert!(scene.engine.resume(id).await.is_err());

        scene.engine.remove(id, true).await.unwrap();

        let kept = std::fs::read(final_dir.join("trilha.raw"));
        assert_eq!(kept.unwrap(), b"da pessoa");
        assert_eq!(hashes(&final_dir).len(), 1);
    });
}

/// A tentativa que falhou no meio deixa arquivos vazios da própria librqbit: eles não pedem confirmação.
#[cfg(unix)]
#[test]
fn sobra_vazia_da_tentativa_que_falhou_nao_impede_tentar_de_novo() {
    with_network(|| async {
        let scene = scenario().await;
        let id = scene.preview.id;
        let locked = scene.destination.join("fotos-da-serra/dia 2");
        std::fs::create_dir_all(&locked).unwrap();
        set_mode(&locked, 0o555);
        let result = scene.engine.add(id, to_dir(&scene.destination)).await;
        set_mode(&locked, 0o755);
        assert!(result.is_err());
        let leftovers = hashes(&scene.destination);
        assert!(!leftovers.is_empty(), "o cenário precisa deixar sobra");

        scene.engine.resume(id).await.unwrap();
        wait_for_state(&scene.engine, id, State::Downloading).await;
    });
}

/// Arquivo esparso de 16 GiB: a conferência demora o bastante para ser pega no meio, sem gastar disco.
#[test]
fn pausar_durante_a_conferencia_mostra_parado_e_retomar_volta_a_verificar() {
    with_network(|| async {
        const BIG_PIECE: u64 = 16 << 20;
        const PIECES: u64 = 1024;
        let scene = scenario().await;
        let name = "distribuicao-exemplo.iso";
        let mut bytes = format!(
            "d4:infod6:lengthi{}e4:name{}:{name}12:piece lengthi{BIG_PIECE}e6:pieces{}:",
            BIG_PIECE * PIECES,
            name.len(),
            PIECES * 20
        )
        .into_bytes();
        bytes.extend(vec![b'h'; PIECES as usize * 20]);
        bytes.extend(b"ee");
        let torrent = scene.destination.parent().unwrap().join("grande.torrent");
        std::fs::write(&torrent, bytes).unwrap();
        let iso = std::fs::File::create(scene.destination.join(name)).unwrap();
        iso.set_len(BIG_PIECE * PIECES).unwrap();

        let engine = &scene.engine;
        let id = engine.preview(Source::File(torrent)).await.unwrap().id;
        let add_options = AddOptions {
            use_existing: true,
            ..to_dir(&scene.destination)
        };
        engine.add(id, add_options).await.unwrap();
        assert_eq!(summary(engine, id).state, State::Verifying);
        assert!(engine.select_files(id, vec![0]).await.is_err());

        engine.pause(id).await.unwrap();
        assert_eq!(summary(engine, id).state, State::Stopped);
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        assert_eq!(summary(engine, id).state, State::Stopped);

        engine.resume(id).await.unwrap();
        wait_for(engine, id, "verificando de novo", |snapshot| {
            let torrent = &snapshot.torrents[0];
            torrent.state == State::Verifying && torrent.downloaded > 0
        })
        .await;

        // Cai sem fechar: ao reabrir, a conferência recomeça sozinha.
        drop(scene.engine);
        let engine = loop {
            match try_open(&scene.state).await {
                Ok(engine) => break engine,
                Err(_) => tokio::time::sleep(std::time::Duration::from_millis(100)).await,
            }
        };
        assert_eq!(summary(&engine, id).state, State::Verifying);
        engine.remove(id, true).await.unwrap();
        assert!(hashes(&scene.destination).is_empty());
    });
}

#[test]
fn segunda_instancia_e_recusada_e_o_estado_fica_intacto() {
    with_network(|| async {
        let scene = scenario().await;
        scene
            .engine
            .add(scene.preview.id, to_dir(&scene.destination))
            .await
            .unwrap();
        let before = std::fs::read(scene.state.join("correnteza.json")).unwrap();
        assert_eq!(try_open(&scene.state).await.err(), Some(Error::StateInUse));
        assert_eq!(
            std::fs::read(scene.state.join("correnteza.json")).unwrap(),
            before
        );
        scene.engine.close().await.unwrap();
        assert_eq!(open(&scene.state).await.snapshot().torrents.len(), 1);
    });
}

#[test]
fn o_ultimo_retrato_se_le_sem_abrir_o_motor() {
    with_network(|| async {
        let scene = scenario().await;
        assert_eq!(seedpace_engine::last_snapshot(&scene.state), Ok(None));
        let id = scene.preview.id;
        scene
            .engine
            .add(id, to_dir(&scene.destination))
            .await
            .unwrap();
        // Com o motor aberto, a lista já está lá: `last_snapshot` não pega a trava.
        let while_open = seedpace_engine::last_snapshot(&scene.state)
            .unwrap()
            .unwrap();
        assert_eq!(while_open.torrents[0].id, id);
        wait_for_state(&scene.engine, id, State::Downloading).await;
        scene.engine.close().await.unwrap();
        let closed = seedpace_engine::last_snapshot(&scene.state)
            .unwrap()
            .unwrap();
        assert_eq!(closed.torrents[0].state, State::Downloading);
        assert_eq!((closed.down_rate, closed.torrents[0].peers), (0, 0));
    });
}
