//! Estado estragado por fora: o app abre, não apaga nem muda arquivo, e diz o que houve.
#![allow(clippy::unwrap_used, reason = "código de teste")]

mod apoio;

use apoio::*;
use correnteza_nucleo::{Erro, Estado};

/// Um torrent completo, que semeou o que já estava no destino, com o motor ainda aberto.
async fn completo() -> (Cenario, Vec<(std::path::PathBuf, String)>) {
    let cena = cenario().await;
    copiar(&cena.origem, &cena.destino.join("fotos-da-serra"));
    let adicao = confirmando(&cena.destino);
    cena.motor.adicionar(cena.previa.id, adicao).await.unwrap();
    esperar_estado(&cena.motor, cena.previa.id, Estado::Semeando).await;
    let antes = hashes(&cena.destino);
    (cena, antes)
}

/// Cada lixo no lugar da lista: `[`, texto cortado, outro formato, JSON fundo e binário.
#[test]
fn lista_estragada_de_varios_jeitos_usa_a_reserva() {
    com_rede(|| async {
        let cena = cenario().await;
        let id = cena.previa.id;
        cena.motor.adicionar(id, em(&cena.destino)).await.unwrap();
        cena.motor.fechar().await.unwrap();
        let principal = cena.estado.join("correnteza.json");
        let bom = std::fs::read(&principal).unwrap();
        let fundo = "[".repeat(1 << 20).into_bytes();
        let lixos = [
            Vec::new(),
            b"null".to_vec(),
            b"{\"torrents\":[]}".to_vec(),
            bom[..bom.len() / 2].to_vec(),
            fundo,
            conteudo(3, 4096),
        ];
        for lixo in lixos {
            std::fs::write(&principal, &lixo).unwrap();
            let motor = abrir(&cena.estado).await;
            esperar_estado(&motor, id, Estado::Baixando).await;
            motor.fechar().await.unwrap();
            let separado = cena.estado.join("correnteza.json.corrompido");
            assert_eq!(
                std::fs::read(separado).unwrap(),
                lixo,
                "o estragado fica guardado"
            );
        }
    });
}

/// `session.json` é da librqbit: estragado, não muda o que o app sabe.
#[test]
fn session_json_estragado_nao_perde_torrent_nem_muda_arquivo() {
    com_rede(|| async {
        let (cena, antes) = completo().await;
        let id = cena.previa.id;
        cena.motor.fechar().await.unwrap();
        let sessao = cena.estado.join("librqbit/session.json");
        for lixo in [&b"{"[..], b"{\"torrents\":{\"0\":{}}}", &[0xff; 3]] {
            std::fs::write(&sessao, lixo).unwrap();
            let motor = abrir(&cena.estado).await;
            esperar_estado(&motor, id, Estado::Semeando).await;
            assert_eq!(motor.retrato().torrents.len(), 1);
            assert_eq!(resumo(&motor, id).baixado, cena.previa.total);
            motor.fechar().await.unwrap();
        }
        assert_eq!(hashes(&cena.destino), antes);
    });
}

/// A librqbit acredita no mapa que diz "falta": o app pode mostrar incompleto o que está inteiro.
/// Nada se perde, e "Verificar de novo" diz a verdade.
#[test]
fn mapa_estragado_nao_muda_arquivo_e_verificar_de_novo_recupera() {
    com_rede(|| async {
        let (cena, antes) = completo().await;
        let id = cena.previa.id;
        cena.motor.fechar().await.unwrap();
        let mapa = cena.estado.join(format!("librqbit/{id}.bitv"));
        assert!(mapa.exists(), "o cenário precisa do mapa");
        for lixo in [&b""[..], b"{", &[0; 64], &[0xff; 3]] {
            std::fs::write(&mapa, lixo).unwrap();
            let motor = abrir(&cena.estado).await;
            assert_eq!(motor.retrato().torrents.len(), 1);
            motor.verificar(id).await.unwrap();
            esperar_estado(&motor, id, Estado::Semeando).await;
            assert_eq!(resumo(&motor, id).baixado, cena.previa.total);
            motor.fechar().await.unwrap();
        }
        assert_eq!(hashes(&cena.destino), antes);
    });
}

/// A direção perigosa: o mapa diz que tudo chegou e falta um arquivo inteiro. Ao reabrir, a librqbit
/// 9.1.0 acredita (a amostra dela ignora o hash que não bate); quem desmente é "Verificar de novo".
#[test]
fn mapa_que_diz_tudo_pronto_e_desmentido_por_verificar_de_novo() {
    com_rede(|| async {
        let cena = cenario().await;
        let raiz = cena.destino.parent().unwrap();
        let id = cena.previa.id;
        let (parte, tem) = semear_parte(raiz, &cena.torrent, &cena.origem).await;
        cena.motor.adicionar(id, em(&cena.destino)).await.unwrap();
        esperar(&cena.motor, id, "a parte", |r| {
            r.torrents[0].estado == Estado::Baixando && r.torrents[0].baixado == tem
        })
        .await;
        cena.motor.fechar().await.unwrap();
        parte.fechar().await.unwrap();
        let mapa = cena.estado.join(format!("librqbit/{id}.bitv"));
        let tamanho = std::fs::metadata(&mapa).unwrap().len() as usize;
        std::fs::write(&mapa, vec![0xff; tamanho]).unwrap();

        let motor = abrir(&cena.estado).await;
        motor.verificar(id).await.unwrap();

        esperar_estado(&motor, id, Estado::Baixando).await;
        assert!(resumo(&motor, id).baixado < cena.previa.total);
    });
}

/// Sem lista, reserva nem `session.json` não há de onde tirar o torrent: o app abre vazio,
/// e os arquivos, a cópia do `.torrent` e os estragados continuam no disco.
#[test]
fn tudo_estragado_abre_vazio_sem_apagar_nada() {
    com_rede(|| async {
        let (cena, antes) = completo().await;
        let id = cena.previa.id;
        cena.motor.fechar().await.unwrap();
        for nome in [
            "correnteza.json",
            "correnteza.json.bak",
            "librqbit/session.json",
        ] {
            std::fs::write(cena.estado.join(nome), "{").unwrap();
        }

        let motor = abrir(&cena.estado).await;

        assert!(motor.retrato().torrents.is_empty());
        assert_eq!(hashes(&cena.destino), antes);
        assert!(cena.estado.join(format!("torrents/{id}.torrent")).exists());
        assert!(cena.estado.join("correnteza.json.corrompido").exists());
    });
}

#[test]
fn copia_do_torrent_cortada_e_refeita_e_sem_nenhuma_o_erro_diz_o_que_fazer() {
    com_rede(|| async {
        let (cena, antes) = completo().await;
        let id = cena.previa.id;
        cena.motor.fechar().await.unwrap();
        let nossa = cena.estado.join(format!("torrents/{id}.torrent"));
        let inteira = std::fs::read(&nossa).unwrap();

        std::fs::write(&nossa, &inteira[..40]).unwrap();
        let motor = abrir(&cena.estado).await;
        esperar_estado(&motor, id, Estado::Semeando).await;
        assert_eq!(std::fs::read(&nossa).unwrap(), inteira);
        motor.fechar().await.unwrap();

        std::fs::write(&nossa, &inteira[..40]).unwrap();
        std::fs::remove_file(cena.estado.join(format!("librqbit/{id}.torrent"))).unwrap();
        let motor = abrir(&cena.estado).await;
        let perdido = resumo(&motor, id);
        assert_eq!(perdido.estado, Estado::ComErro);
        assert!(
            perdido
                .erro
                .unwrap()
                .contains("adicione o .torrent de novo")
        );
        assert_eq!(hashes(&cena.destino), antes);
    });
}

#[cfg(unix)]
#[test]
fn pasta_sem_leitura_fica_com_erro_sem_apagar_e_volta_com_tentar_de_novo() {
    use std::os::unix::fs::PermissionsExt;
    com_rede(|| async {
        let (cena, antes) = completo().await;
        let id = cena.previa.id;
        cena.motor.fechar().await.unwrap();
        let pasta = cena.destino.join("fotos-da-serra");
        let permitir = |modo| {
            std::fs::set_permissions(&pasta, std::fs::Permissions::from_mode(modo)).unwrap();
        };
        permitir(0o000);

        let motor = abrir(&cena.estado).await;
        let estado = resumo(&motor, id).estado;
        let apagado = motor.verificar(id).await;
        permitir(0o755);

        assert_eq!(estado, Estado::ComErro);
        assert!(
            matches!(apagado, Err(Erro::Disco(_) | Erro::Motor(_))),
            "{apagado:?}"
        );
        assert_eq!(hashes(&cena.destino), antes);
        motor.retomar(id).await.unwrap();
        esperar_estado(&motor, id, Estado::Semeando).await;
    });
}

#[test]
fn pasta_de_estado_que_nao_e_pasta_e_erro_claro() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let arquivo = temporaria.path().join("estado");
        std::fs::write(&arquivo, "da pessoa").unwrap();
        let erro = tentar_abrir(&arquivo).await.err();
        assert!(matches!(erro, Some(Erro::Disco(_))), "{erro:?}");
        assert_eq!(std::fs::read(&arquivo).unwrap(), b"da pessoa");
    });
}
