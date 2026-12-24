//! Magnet: a busca sobrevive a fechar, não depende de quem pediu e pode ser cancelada.
#![allow(clippy::unwrap_used, reason = "código de teste")]

mod support;

use seedpace_core::{AddOptions, Error, Id, Source, State};
use support::*;

fn magnet(id: Id) -> String {
    format!(
        "magnet:?xt=urn:btih:{id}&dn=fotos-da-serra&tr={}",
        Tracker::url()
    )
}

#[test]
fn sem_pedido_a_busca_sobrevive_a_reabrir_e_espera_a_escolha() {
    com_rede(|| async {
        let cena = cenario().await;
        let root = cena.destination.parent().unwrap();
        let id = cena.previa.id;
        // Quem pediu a prévia desiste: o diálogo fechou.
        let prazo = std::time::Duration::from_millis(300);
        let pedido = cena.motor.previa(Source::Magnet(magnet(id)));
        assert!(tokio::time::timeout(prazo, pedido).await.is_err());
        assert_eq!(resumo(&cena.motor, id).state, State::FetchingMetadata);
        assert_eq!(resumo(&cena.motor, id).name, "fotos-da-serra");
        cena.motor.fechar().await.unwrap();

        let motor = abrir(&cena.state).await;
        assert_eq!(resumo(&motor, id).state, State::FetchingMetadata);
        assert!(motor.previa(Source::Pending(id)).await.is_err());
        let semeador = semear(&root.join("semeador"), &cena.torrent, &root.join("origem")).await;
        esperar_estado(&motor, id, State::Stopped).await;
        assert!(resumo(&motor, id).awaiting_choice);
        assert!(motor.retomar(id).await.is_err(), "falta escolher a pasta");
        motor.fechar().await.unwrap();

        let motor = abrir(&cena.state).await;
        assert!(resumo(&motor, id).awaiting_choice);
        assert!(hashes(&cena.destination).is_empty());
        let previa = motor.previa(Source::Pending(id)).await.unwrap();
        assert_eq!(previa, cena.previa);
        motor.adicionar(id, em(&cena.destination)).await.unwrap();
        esperar_estado(&motor, id, State::Seeding).await;
        assert!(!resumo(&motor, id).awaiting_choice);
        assert_eq!(motor.retrato().torrents.len(), 1);
        assert_eq!(
            hashes(&cena.destination.join("fotos-da-serra")),
            hashes(&cena.origem)
        );
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn com_dialogo_aberto_a_previa_devolve_a_lista() {
    com_rede(|| async {
        let cena = cenario().await;
        let root = cena.destination.parent().unwrap();
        let semeador = semear(&root.join("semeador"), &cena.torrent, &root.join("origem")).await;
        let previa = cena
            .motor
            .previa(Source::Magnet(magnet(cena.previa.id)))
            .await;
        assert_eq!(previa.unwrap(), cena.previa);
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn com_pedido_guardado_baixa_sozinho_depois_de_reabrir() {
    com_rede(|| async {
        let cena = cenario().await;
        let root = cena.destination.parent().unwrap();
        let adicao = AddOptions {
            files: Some(vec![1]),
            ..em(&cena.destination)
        };
        let id = cena
            .motor
            .adicionar_magnet(magnet(cena.previa.id), adicao)
            .await
            .unwrap();
        assert_eq!(id, cena.previa.id);
        assert_eq!(resumo(&cena.motor, id).state, State::FetchingMetadata);
        cena.motor.fechar().await.unwrap();

        let motor = abrir(&cena.state).await;
        let semeador = semear(&root.join("semeador"), &cena.torrent, &root.join("origem")).await;
        esperar_estado(&motor, id, State::Seeding).await;
        let selected = &cena.previa.files[1];
        assert_eq!(resumo(&motor, id).size, selected.size);
        assert_eq!(
            sha256(&cena.destination.join("fotos-da-serra").join(&selected.path)),
            sha256(&cena.origem.join(&selected.path))
        );
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn pedido_guardado_que_o_destino_recusa_fica_com_erro_e_aceita_outra_pasta() {
    com_rede(|| async {
        let cena = cenario().await;
        let root = cena.destination.parent().unwrap();
        std::fs::create_dir(cena.destination.join("fotos-da-serra")).unwrap();
        std::fs::write(
            cena.destination.join("fotos-da-serra/trilha.raw"),
            "da pessoa",
        )
        .unwrap();
        let antes = hashes(&cena.destination);
        let semeador = semear(&root.join("semeador"), &cena.torrent, &root.join("origem")).await;

        let pedido = cena
            .motor
            .adicionar_magnet(magnet(cena.previa.id), em(&cena.destination));
        let id = pedido.await.unwrap();
        esperar_estado(&cena.motor, id, State::Failed).await;
        assert!(
            resumo(&cena.motor, id)
                .error
                .unwrap()
                .contains("trilha.raw")
        );
        assert!(cena.motor.retomar(id).await.is_err());
        assert_eq!(hashes(&cena.destination), antes);

        let outra = root.join("outra");
        std::fs::create_dir(&outra).unwrap();
        cena.motor.adicionar(id, em(&outra)).await.unwrap();
        esperar_estado(&cena.motor, id, State::Seeding).await;
        assert_eq!(hashes(&outra.join("fotos-da-serra")), hashes(&cena.origem));
        assert_eq!(hashes(&cena.destination), antes);
        semeador.fechar().await.unwrap();
    });
}

/// O magnet entrou antes, então ao reabrir ele vem antes do dono dos arquivos.
#[test]
fn magnet_recusado_por_destino_de_outro_continua_recusado_ao_reabrir() {
    com_rede(|| async {
        let mut cena = cenario().await;
        let root = cena.destination.parent().unwrap().to_owned();
        let pasta_final = cena.destination.join("fotos-da-serra");
        let outra_origem = root.join("outra-origem/fotos-da-serra");
        for (index, arquivo) in cena.previa.files.iter().enumerate() {
            let path = outra_origem.join(&arquivo.path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, conteudo(90 + index as u64, 150_000)).unwrap();
        }
        let outro = root.join("outro.torrent");
        criar_torrent(&outra_origem, &outro).await;
        let lido = cena.motor.previa(Source::File(outro.clone())).await;
        let intruso = magnet(lido.unwrap().id);

        let id = cena.previa.id;
        let adicao = confirmando(&cena.destination);
        let pedido = cena.motor.adicionar_magnet(intruso, adicao.clone());
        let intruso = pedido.await.unwrap();
        copiar(&cena.origem, &pasta_final);
        cena.motor.adicionar(id, adicao).await.unwrap();
        esperar_estado(&cena.motor, id, State::Seeding).await;
        let semeador = semear(&root.join("semeador"), &outro, &root.join("outra-origem")).await;
        esperar_estado(&cena.motor, intruso, State::Failed).await;
        let reason = resumo(&cena.motor, intruso).error;
        assert!(reason.as_ref().unwrap().contains(&id.to_string()));

        // Na segunda volta o dono perdeu as duas cópias do `.torrent`: só o nome e a pasta dizem o que é dele.
        for do_dono in [State::Seeding, State::Failed] {
            cena.motor.fechar().await.unwrap();
            if do_dono == State::Failed {
                for dir in ["torrents", "librqbit"] {
                    let copia = cena.state.join(dir).join(format!("{id}.torrent"));
                    std::fs::remove_file(copia).unwrap();
                }
            }
            cena.motor = abrir(&cena.state).await;
            esperar_estado(&cena.motor, id, do_dono).await;
            assert_eq!(resumo(&cena.motor, intruso).state, State::Failed);
            if do_dono == State::Seeding {
                assert_eq!(
                    resumo(&cena.motor, intruso).error,
                    reason,
                    "aponta o arquivo"
                );
            }
            assert!(cena.motor.retomar(intruso).await.is_err());
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            assert_eq!(hashes(&pasta_final), hashes(&cena.origem));
        }
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn cancelar_durante_a_busca_nao_deixa_nada() {
    com_rede(|| async {
        let cena = cenario().await;
        let id = cena
            .motor
            .adicionar_magnet(magnet(cena.previa.id), em(&cena.destination))
            .await
            .unwrap();
        cena.motor.remover(id, true).await.unwrap();

        assert!(cena.motor.retrato().torrents.is_empty());
        assert!(hashes(&cena.destination).is_empty());
        assert!(hashes(&cena.state.join("torrents")).is_empty());
        cena.motor.fechar().await.unwrap();
        assert!(abrir(&cena.state).await.retrato().torrents.is_empty());
    });
}

#[test]
fn magnet_sem_como_achar_pares_ou_com_pasta_ruim_e_recusado_na_hora() {
    com_rede(|| async {
        let cena = cenario().await;
        let sem_tracker = format!("magnet:?xt=urn:btih:{}", cena.previa.id);
        let error = cena.motor.previa(Source::Magnet(sem_tracker)).await;
        assert!(matches!(error, Err(Error::Engine(_))), "{error:?}");
        let sumida = em(&cena.destination.join("sumida"));
        let error = cena
            .motor
            .adicionar_magnet(magnet(cena.previa.id), sumida)
            .await;
        assert!(matches!(error, Err(Error::Disk(_))), "{error:?}");
        assert!(cena.motor.retrato().torrents.is_empty());
    });
}
