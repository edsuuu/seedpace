//! O que é da pessoa não muda: nomes iguais, maiúsculas trocadas, links simbólicos e dois torrents
//! com o mesmo `README.txt`.
#![allow(clippy::unwrap_used, reason = "código de teste")]

mod support;

use std::path::{Path, PathBuf};

use seedpace_core::{Error, Id, Source, State};
use seedpace_engine::Engine;
use support::*;

async fn read(engine: &Engine, torrent: &Path) -> Id {
    let source = Source::File(torrent.to_owned());
    engine.preview(source).await.unwrap().id
}

/// No macOS `TRILHA.RAW` é o mesmo arquivo que `trilha.raw`; no Linux são dois. Nos dois, não muda.
#[test]
fn arquivos_da_pessoa_com_maiusculas_trocadas_ficam_iguais() {
    with_network(|| async {
        let scene = scenario().await;
        let root = scene.destination.parent().unwrap();
        let dir = scene.destination.join("FOTOS-DA-SERRA");
        std::fs::create_dir_all(dir.join("DIA 2")).unwrap();
        std::fs::write(dir.join("TRILHA.RAW"), "da pessoa").unwrap();
        std::fs::write(dir.join("DIA 2/Mirante.RAW"), "também").unwrap();
        let before = hashes(&scene.destination);
        let seeder =
            start_seeder(&root.join("semeador"), &scene.torrent, &root.join("origem")).await;

        let result = scene
            .engine
            .add(scene.preview.id, to_dir(&scene.destination))
            .await;

        if !cfg!(target_os = "linux") {
            assert!(
                matches!(&result, Err(Error::DestinationOccupied { existing }) if existing.len() == 2),
                "{result:?}"
            );
            assert_eq!(hashes(&scene.destination), before);
        } else {
            result.unwrap();
            wait_for_state(&scene.engine, scene.preview.id, State::Seeding).await;
            let after = hashes(&scene.destination);
            assert!(before.iter().all(|file| after.contains(file)));
        }
        seeder.close().await.unwrap();
    });
}

#[cfg(unix)]
#[test]
fn pasta_do_torrent_que_e_link_para_pasta_da_pessoa_nao_muda_nada() {
    use std::os::unix::fs::symlink;
    with_network(|| async {
        let scene = scenario().await;
        let root = scene.destination.parent().unwrap();
        let outside = root.join("documentos");
        let inside = scene.destination.join("documentos");
        for dir in [&outside, &inside] {
            std::fs::create_dir(dir).unwrap();
            std::fs::write(dir.join("trilha.raw"), "da pessoa").unwrap();
        }
        let (outside_before, inside_before) = (hashes(&outside), hashes(&inside));
        let link = scene.destination.join("fotos-da-serra");

        symlink(&outside, &link).unwrap();
        for add_options in [to_dir(&scene.destination), confirming(&scene.destination)] {
            let error = scene.engine.add(scene.preview.id, add_options).await;
            assert!(
                matches!(error, Err(Error::PathRejected { .. })),
                "{error:?}"
            );
        }
        std::fs::remove_file(&link).unwrap();

        // Para dentro da pasta escolhida o link vale, mas o que está lá pede confirmação.
        symlink(&inside, &link).unwrap();
        let error = scene
            .engine
            .add(scene.preview.id, to_dir(&scene.destination))
            .await;
        assert!(
            matches!(error, Err(Error::DestinationOccupied { .. })),
            "{error:?}"
        );

        assert_eq!(hashes(&outside), outside_before);
        assert_eq!(hashes(&inside), inside_before);
        assert!(scene.engine.snapshot().torrents.is_empty());
    });
}

/// Um link pode dar outro nome à pasta de um torrent que já está na lista.
#[cfg(unix)]
#[test]
fn link_para_a_pasta_de_outro_torrent_e_recusado_mesmo_com_confirmacao() {
    with_network(|| async {
        let scene = scenario().await;
        let root = scene.destination.parent().unwrap();
        // Mesmos nomes de arquivo e mesmos tamanhos, outro conteúdo e outro nome de torrent.
        let other = generate_files(&root.join("outra"), "copia", 100_000);
        std::fs::write(other.join("trilha.raw"), content(9, 102_000)).unwrap();
        let torrent = root.join("copia.torrent");
        make_torrent(&other, &torrent).await;
        let seeder =
            start_seeder(&root.join("semeador"), &scene.torrent, &root.join("origem")).await;
        scene
            .engine
            .add(scene.preview.id, to_dir(&scene.destination))
            .await
            .unwrap();
        wait_for_state(&scene.engine, scene.preview.id, State::Seeding).await;
        let first = scene.destination.join("fotos-da-serra");
        let before = hashes(&first);
        std::os::unix::fs::symlink(&first, scene.destination.join("copia")).unwrap();
        let id = read(&scene.engine, &torrent).await;

        let error = scene.engine.add(id, confirming(&scene.destination)).await;

        assert!(
            matches!(error, Err(Error::DestinationOwned { owner, .. }) if owner == scene.preview.id),
            "{error:?}"
        );
        assert_eq!(hashes(&first), before);
        seeder.close().await.unwrap();
    });
}

/// Cria um torrent com um `README.txt` e devolve o `.torrent` e o conteúdo de origem.
async fn readme(root: &Path, name: &str, seed: u64, single: bool) -> (PathBuf, PathBuf) {
    let origin = root.join(name);
    std::fs::create_dir(&origin).unwrap();
    std::fs::write(origin.join("README.txt"), content(seed, 40_000)).unwrap();
    let torrent = root.join(format!("{name}.torrent"));
    let source = match single {
        true => origin.join("README.txt"),
        false => origin.clone(),
    };
    make_torrent(&source, &torrent).await;
    (torrent, origin)
}

#[test]
fn dois_torrents_com_leiame_nao_pisam_um_no_outro_nem_no_da_pessoa() {
    with_network(|| async {
        let temp = temp_dir();
        let root = temp.path();
        let destination = root.join("destino");
        std::fs::create_dir(&destination).unwrap();
        let users_file = destination.join("README.txt");
        std::fs::write(&users_file, "da pessoa").unwrap();
        let before = sha256(&users_file);
        let engine = open(&root.join("estado")).await;

        // Cada um com a sua subpasta.
        for (name, seed) in [("disco", 1), ("fotos", 2)] {
            let (torrent, _) = readme(root, name, seed, false).await;
            let id = read(&engine, &torrent).await;
            engine.add(id, to_dir(&destination)).await.unwrap();
        }
        assert_eq!(engine.snapshot().torrents.len(), 2);

        // Soltos, os dois iriam para o `README.txt` que já é da pessoa.
        let (one, _) = readme(root, "um", 3, true).await;
        let (other, _) = readme(root, "outro", 4, true).await;
        let (one, other) = (read(&engine, &one).await, read(&engine, &other).await);
        let error = engine.add(one, to_dir(&destination)).await;
        assert!(
            matches!(error, Err(Error::DestinationOccupied { .. })),
            "{error:?}"
        );
        assert_eq!(sha256(&users_file), before);

        // Sem o arquivo da pessoa, o primeiro entra e o segundo é recusado, com ou sem confirmação.
        let free = root.join("livre");
        std::fs::create_dir(&free).unwrap();
        engine.add(one, to_dir(&free)).await.unwrap();
        for add_options in [to_dir(&free), confirming(&free)] {
            let error = engine.add(other, add_options).await;
            assert!(
                matches!(error, Err(Error::DestinationOwned { owner, .. }) if owner == one),
                "{error:?}"
            );
        }
        assert_eq!(sha256(&users_file), before);
    });
}
