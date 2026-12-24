//! O que é da pessoa não muda: nomes iguais, maiúsculas trocadas, links simbólicos e dois torrents
//! com o mesmo `README.txt`.
#![allow(clippy::unwrap_used, reason = "código de teste")]

mod support;

use std::path::{Path, PathBuf};

use seedpace_core::{Error, Id, Source, State};
use seedpace_engine::Engine;
use support::*;

async fn ler(motor: &Engine, torrent: &Path) -> Id {
    let fonte = Source::File(torrent.to_owned());
    motor.previa(fonte).await.unwrap().id
}

/// No macOS `TRILHA.RAW` é o mesmo arquivo que `trilha.raw`; no Linux são dois. Nos dois, não muda.
#[test]
fn arquivos_da_pessoa_com_maiusculas_trocadas_ficam_iguais() {
    com_rede(|| async {
        let cena = cenario().await;
        let root = cena.destination.parent().unwrap();
        let dir = cena.destination.join("FOTOS-DA-SERRA");
        std::fs::create_dir_all(dir.join("DIA 2")).unwrap();
        std::fs::write(dir.join("TRILHA.RAW"), "da pessoa").unwrap();
        std::fs::write(dir.join("DIA 2/Mirante.RAW"), "também").unwrap();
        let antes = hashes(&cena.destination);
        let semeador = semear(&root.join("semeador"), &cena.torrent, &root.join("origem")).await;

        let resultado = cena
            .motor
            .adicionar(cena.previa.id, em(&cena.destination))
            .await;

        if !cfg!(target_os = "linux") {
            assert!(
                matches!(&resultado, Err(Error::DestinationOccupied { existing }) if existing.len() == 2),
                "{resultado:?}"
            );
            assert_eq!(hashes(&cena.destination), antes);
        } else {
            resultado.unwrap();
            esperar_estado(&cena.motor, cena.previa.id, State::Seeding).await;
            let depois = hashes(&cena.destination);
            assert!(antes.iter().all(|arquivo| depois.contains(arquivo)));
        }
        semeador.fechar().await.unwrap();
    });
}

#[cfg(unix)]
#[test]
fn pasta_do_torrent_que_e_link_para_pasta_da_pessoa_nao_muda_nada() {
    use std::os::unix::fs::symlink;
    com_rede(|| async {
        let cena = cenario().await;
        let root = cena.destination.parent().unwrap();
        let fora = root.join("documentos");
        let dentro = cena.destination.join("documentos");
        for dir in [&fora, &dentro] {
            std::fs::create_dir(dir).unwrap();
            std::fs::write(dir.join("trilha.raw"), "da pessoa").unwrap();
        }
        let (antes_fora, antes_dentro) = (hashes(&fora), hashes(&dentro));
        let link = cena.destination.join("fotos-da-serra");

        symlink(&fora, &link).unwrap();
        for adicao in [em(&cena.destination), confirmando(&cena.destination)] {
            let error = cena.motor.adicionar(cena.previa.id, adicao).await;
            assert!(
                matches!(error, Err(Error::PathRejected { .. })),
                "{error:?}"
            );
        }
        std::fs::remove_file(&link).unwrap();

        // Para dentro da pasta escolhida o link vale, mas o que está lá pede confirmação.
        symlink(&dentro, &link).unwrap();
        let error = cena
            .motor
            .adicionar(cena.previa.id, em(&cena.destination))
            .await;
        assert!(
            matches!(error, Err(Error::DestinationOccupied { .. })),
            "{error:?}"
        );

        assert_eq!(hashes(&fora), antes_fora);
        assert_eq!(hashes(&dentro), antes_dentro);
        assert!(cena.motor.retrato().torrents.is_empty());
    });
}

/// Um link pode dar outro nome à pasta de um torrent que já está na lista.
#[cfg(unix)]
#[test]
fn link_para_a_pasta_de_outro_torrent_e_recusado_mesmo_com_confirmacao() {
    com_rede(|| async {
        let cena = cenario().await;
        let root = cena.destination.parent().unwrap();
        // Mesmos nomes de arquivo e mesmos tamanhos, outro conteúdo e outro nome de torrent.
        let outra = gerar_arquivos(&root.join("outra"), "copia", 100_000);
        std::fs::write(outra.join("trilha.raw"), conteudo(9, 102_000)).unwrap();
        let torrent = root.join("copia.torrent");
        criar_torrent(&outra, &torrent).await;
        let semeador = semear(&root.join("semeador"), &cena.torrent, &root.join("origem")).await;
        cena.motor
            .adicionar(cena.previa.id, em(&cena.destination))
            .await
            .unwrap();
        esperar_estado(&cena.motor, cena.previa.id, State::Seeding).await;
        let primeira = cena.destination.join("fotos-da-serra");
        let antes = hashes(&primeira);
        std::os::unix::fs::symlink(&primeira, cena.destination.join("copia")).unwrap();
        let id = ler(&cena.motor, &torrent).await;

        let error = cena
            .motor
            .adicionar(id, confirmando(&cena.destination))
            .await;

        assert!(
            matches!(error, Err(Error::DestinationOwned { owner, .. }) if owner == cena.previa.id),
            "{error:?}"
        );
        assert_eq!(hashes(&primeira), antes);
        semeador.fechar().await.unwrap();
    });
}

/// Cria um torrent com um `README.txt` e devolve o `.torrent` e o conteúdo de origem.
async fn leiame(root: &Path, name: &str, semente: u64, solto: bool) -> (PathBuf, PathBuf) {
    let origem = root.join(name);
    std::fs::create_dir(&origem).unwrap();
    std::fs::write(origem.join("README.txt"), conteudo(semente, 40_000)).unwrap();
    let torrent = root.join(format!("{name}.torrent"));
    let fonte = match solto {
        true => origem.join("README.txt"),
        false => origem.clone(),
    };
    criar_torrent(&fonte, &torrent).await;
    (torrent, origem)
}

#[test]
fn dois_torrents_com_leiame_nao_pisam_um_no_outro_nem_no_da_pessoa() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let root = temporaria.path();
        let destination = root.join("destino");
        std::fs::create_dir(&destination).unwrap();
        let da_pessoa = destination.join("README.txt");
        std::fs::write(&da_pessoa, "da pessoa").unwrap();
        let antes = sha256(&da_pessoa);
        let motor = abrir(&root.join("estado")).await;

        // Cada um com a sua subpasta.
        for (name, semente) in [("disco", 1), ("fotos", 2)] {
            let (torrent, _) = leiame(root, name, semente, false).await;
            let id = ler(&motor, &torrent).await;
            motor.adicionar(id, em(&destination)).await.unwrap();
        }
        assert_eq!(motor.retrato().torrents.len(), 2);

        // Soltos, os dois iriam para o `README.txt` que já é da pessoa.
        let (um, _) = leiame(root, "um", 3, true).await;
        let (outro, _) = leiame(root, "outro", 4, true).await;
        let (um, outro) = (ler(&motor, &um).await, ler(&motor, &outro).await);
        let error = motor.adicionar(um, em(&destination)).await;
        assert!(
            matches!(error, Err(Error::DestinationOccupied { .. })),
            "{error:?}"
        );
        assert_eq!(sha256(&da_pessoa), antes);

        // Sem o arquivo da pessoa, o primeiro entra e o segundo é recusado, com ou sem confirmação.
        let livre = root.join("livre");
        std::fs::create_dir(&livre).unwrap();
        motor.adicionar(um, em(&livre)).await.unwrap();
        for adicao in [em(&livre), confirmando(&livre)] {
            let error = motor.adicionar(outro, adicao).await;
            assert!(
                matches!(error, Err(Error::DestinationOwned { owner, .. }) if owner == um),
                "{error:?}"
            );
        }
        assert_eq!(sha256(&da_pessoa), antes);
    });
}
