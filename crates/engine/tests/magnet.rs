//! Magnet: a busca sobrevive a fechar, não depende de quem pediu e pode ser cancelada.
#![allow(clippy::unwrap_used, reason = "código de teste")]

mod support;

use seedpace_core::{Adicao, Erro, Estado, Fonte, Id};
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
        let raiz = cena.destino.parent().unwrap();
        let id = cena.previa.id;
        // Quem pediu a prévia desiste: o diálogo fechou.
        let prazo = std::time::Duration::from_millis(300);
        let pedido = cena.motor.previa(Fonte::Magnet(magnet(id)));
        assert!(tokio::time::timeout(prazo, pedido).await.is_err());
        assert_eq!(resumo(&cena.motor, id).estado, Estado::BuscandoMetadados);
        assert_eq!(resumo(&cena.motor, id).nome, "fotos-da-serra");
        cena.motor.fechar().await.unwrap();

        let motor = abrir(&cena.estado).await;
        assert_eq!(resumo(&motor, id).estado, Estado::BuscandoMetadados);
        assert!(motor.previa(Fonte::Pendente(id)).await.is_err());
        let semeador = semear(&raiz.join("semeador"), &cena.torrent, &raiz.join("origem")).await;
        esperar_estado(&motor, id, Estado::Parado).await;
        assert!(resumo(&motor, id).aguarda_escolha);
        assert!(motor.retomar(id).await.is_err(), "falta escolher a pasta");
        motor.fechar().await.unwrap();

        let motor = abrir(&cena.estado).await;
        assert!(resumo(&motor, id).aguarda_escolha);
        assert!(hashes(&cena.destino).is_empty());
        let previa = motor.previa(Fonte::Pendente(id)).await.unwrap();
        assert_eq!(previa, cena.previa);
        motor.adicionar(id, em(&cena.destino)).await.unwrap();
        esperar_estado(&motor, id, Estado::Semeando).await;
        assert!(!resumo(&motor, id).aguarda_escolha);
        assert_eq!(motor.retrato().torrents.len(), 1);
        assert_eq!(
            hashes(&cena.destino.join("fotos-da-serra")),
            hashes(&cena.origem)
        );
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn com_dialogo_aberto_a_previa_devolve_a_lista() {
    com_rede(|| async {
        let cena = cenario().await;
        let raiz = cena.destino.parent().unwrap();
        let semeador = semear(&raiz.join("semeador"), &cena.torrent, &raiz.join("origem")).await;
        let previa = cena
            .motor
            .previa(Fonte::Magnet(magnet(cena.previa.id)))
            .await;
        assert_eq!(previa.unwrap(), cena.previa);
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn com_pedido_guardado_baixa_sozinho_depois_de_reabrir() {
    com_rede(|| async {
        let cena = cenario().await;
        let raiz = cena.destino.parent().unwrap();
        let adicao = Adicao {
            arquivos: Some(vec![1]),
            ..em(&cena.destino)
        };
        let id = cena
            .motor
            .adicionar_magnet(magnet(cena.previa.id), adicao)
            .await
            .unwrap();
        assert_eq!(id, cena.previa.id);
        assert_eq!(resumo(&cena.motor, id).estado, Estado::BuscandoMetadados);
        cena.motor.fechar().await.unwrap();

        let motor = abrir(&cena.estado).await;
        let semeador = semear(&raiz.join("semeador"), &cena.torrent, &raiz.join("origem")).await;
        esperar_estado(&motor, id, Estado::Semeando).await;
        let escolhido = &cena.previa.arquivos[1];
        assert_eq!(resumo(&motor, id).tamanho, escolhido.tamanho);
        assert_eq!(
            sha256(&cena.destino.join("fotos-da-serra").join(&escolhido.caminho)),
            sha256(&cena.origem.join(&escolhido.caminho))
        );
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn pedido_guardado_que_o_destino_recusa_fica_com_erro_e_aceita_outra_pasta() {
    com_rede(|| async {
        let cena = cenario().await;
        let raiz = cena.destino.parent().unwrap();
        std::fs::create_dir(cena.destino.join("fotos-da-serra")).unwrap();
        std::fs::write(cena.destino.join("fotos-da-serra/trilha.raw"), "da pessoa").unwrap();
        let antes = hashes(&cena.destino);
        let semeador = semear(&raiz.join("semeador"), &cena.torrent, &raiz.join("origem")).await;

        let pedido = cena
            .motor
            .adicionar_magnet(magnet(cena.previa.id), em(&cena.destino));
        let id = pedido.await.unwrap();
        esperar_estado(&cena.motor, id, Estado::ComErro).await;
        assert!(resumo(&cena.motor, id).erro.unwrap().contains("trilha.raw"));
        assert!(cena.motor.retomar(id).await.is_err());
        assert_eq!(hashes(&cena.destino), antes);

        let outra = raiz.join("outra");
        std::fs::create_dir(&outra).unwrap();
        cena.motor.adicionar(id, em(&outra)).await.unwrap();
        esperar_estado(&cena.motor, id, Estado::Semeando).await;
        assert_eq!(hashes(&outra.join("fotos-da-serra")), hashes(&cena.origem));
        assert_eq!(hashes(&cena.destino), antes);
        semeador.fechar().await.unwrap();
    });
}

/// O magnet entrou antes, então ao reabrir ele vem antes do dono dos arquivos.
#[test]
fn magnet_recusado_por_destino_de_outro_continua_recusado_ao_reabrir() {
    com_rede(|| async {
        let mut cena = cenario().await;
        let raiz = cena.destino.parent().unwrap().to_owned();
        let pasta_final = cena.destino.join("fotos-da-serra");
        let outra_origem = raiz.join("outra-origem/fotos-da-serra");
        for (indice, arquivo) in cena.previa.arquivos.iter().enumerate() {
            let caminho = outra_origem.join(&arquivo.caminho);
            std::fs::create_dir_all(caminho.parent().unwrap()).unwrap();
            std::fs::write(caminho, conteudo(90 + indice as u64, 150_000)).unwrap();
        }
        let outro = raiz.join("outro.torrent");
        criar_torrent(&outra_origem, &outro).await;
        let lido = cena.motor.previa(Fonte::Arquivo(outro.clone())).await;
        let intruso = magnet(lido.unwrap().id);

        let id = cena.previa.id;
        let adicao = confirmando(&cena.destino);
        let pedido = cena.motor.adicionar_magnet(intruso, adicao.clone());
        let intruso = pedido.await.unwrap();
        copiar(&cena.origem, &pasta_final);
        cena.motor.adicionar(id, adicao).await.unwrap();
        esperar_estado(&cena.motor, id, Estado::Semeando).await;
        let semeador = semear(&raiz.join("semeador"), &outro, &raiz.join("outra-origem")).await;
        esperar_estado(&cena.motor, intruso, Estado::ComErro).await;
        let motivo = resumo(&cena.motor, intruso).erro;
        assert!(motivo.as_ref().unwrap().contains(&id.to_string()));

        // Na segunda volta o dono perdeu as duas cópias do `.torrent`: só o nome e a pasta dizem o que é dele.
        for do_dono in [Estado::Semeando, Estado::ComErro] {
            cena.motor.fechar().await.unwrap();
            if do_dono == Estado::ComErro {
                for pasta in ["torrents", "librqbit"] {
                    let copia = cena.estado.join(pasta).join(format!("{id}.torrent"));
                    std::fs::remove_file(copia).unwrap();
                }
            }
            cena.motor = abrir(&cena.estado).await;
            esperar_estado(&cena.motor, id, do_dono).await;
            assert_eq!(resumo(&cena.motor, intruso).estado, Estado::ComErro);
            if do_dono == Estado::Semeando {
                assert_eq!(
                    resumo(&cena.motor, intruso).erro,
                    motivo,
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
            .adicionar_magnet(magnet(cena.previa.id), em(&cena.destino))
            .await
            .unwrap();
        cena.motor.remover(id, true).await.unwrap();

        assert!(cena.motor.retrato().torrents.is_empty());
        assert!(hashes(&cena.destino).is_empty());
        assert!(hashes(&cena.estado.join("torrents")).is_empty());
        cena.motor.fechar().await.unwrap();
        assert!(abrir(&cena.estado).await.retrato().torrents.is_empty());
    });
}

#[test]
fn magnet_sem_como_achar_pares_ou_com_pasta_ruim_e_recusado_na_hora() {
    com_rede(|| async {
        let cena = cenario().await;
        let sem_tracker = format!("magnet:?xt=urn:btih:{}", cena.previa.id);
        let erro = cena.motor.previa(Fonte::Magnet(sem_tracker)).await;
        assert!(matches!(erro, Err(Erro::Motor(_))), "{erro:?}");
        let sumida = em(&cena.destino.join("sumida"));
        let erro = cena
            .motor
            .adicionar_magnet(magnet(cena.previa.id), sumida)
            .await;
        assert!(matches!(erro, Err(Erro::Disco(_))), "{erro:?}");
        assert!(cena.motor.retrato().torrents.is_empty());
    });
}
