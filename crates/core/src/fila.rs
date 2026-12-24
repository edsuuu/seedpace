//! Quem baixa, quem espera e quem para de semear.

use crate::{
    contrato::Id,
    state::{Fatos, Intencao, Situacao},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Regras {
    pub max_downloading: u32,
    pub ratio_target: Option<f32>,
}

/// O motor aplica com `pause`/`unpause` e grava a intenção correspondente:
/// `Iniciar` vira `Rodar` (ou mantém `SemearSemMeta`) e as pausas viram a pausa de mesmo nome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acao {
    Iniciar(Id),
    PausarPelaFila(Id),
    PausarPelaMeta(Id),
}

/// `fatos` vem na ordem da fila. Só devolve o que muda: aplicado o resultado, a próxima
/// chamada com os mesmos torrents volta vazia.
///
/// Quem está conferindo não ocupa vaga nem recebe ação, porque ainda não se sabe se está completo.
pub fn decidir(fatos: &[Fatos], regras: &Regras) -> Vec<Acao> {
    let mut vagas = regras.max_downloading;
    let mut acoes = Vec::new();
    for torrent in fatos {
        if torrent.intencao == Intencao::PausadoPelaPessoa {
            continue;
        }
        let ativo = match torrent.situacao {
            Situacao::Ativo => true,
            Situacao::Pausado | Situacao::ConferenciaInterrompida => false,
            _ => continue,
        };
        let (deve_rodar, pausa, reason) = if torrent.concluido {
            let parar =
                torrent.intencao != Intencao::SemearSemMeta && meta_atingida(torrent, regras);
            (
                !parar,
                Acao::PausarPelaMeta(torrent.id),
                Intencao::PausadoPelaMeta,
            )
        } else {
            let tem_vaga = vagas > 0;
            vagas = vagas.saturating_sub(1);
            (
                tem_vaga,
                Acao::PausarPelaFila(torrent.id),
                Intencao::PausadoPelaFila,
            )
        };
        if deve_rodar && !ativo {
            acoes.push(Acao::Iniciar(torrent.id));
        }
        if !deve_rodar && (ativo || torrent.intencao != reason) {
            acoes.push(pausa);
        }
    }
    acoes
}

/// A intenção depois que a pessoa manda retomar. Quem já bateu a meta semeia sem meta;
/// sem isso a fila pausaria de novo e o botão não faria nada.
pub fn ao_retomar(torrent: &Fatos, regras: &Regras) -> Intencao {
    if torrent.concluido && meta_atingida(torrent, regras) {
        return Intencao::SemearSemMeta;
    }
    Intencao::Rodar
}

fn meta_atingida(torrent: &Fatos, regras: &Regras) -> bool {
    let Some(alvo) = regras.ratio_target else {
        return false;
    };
    torrent.size > 0 && torrent.uploaded as f64 / torrent.size as f64 >= f64::from(alvo)
}

/// Soma o enviado por diferenças, porque o contador da librqbit recomeça a cada retomada.
/// `atual` é `None` quando o torrent não está ativo. Devolve o novo `(acumulado, ultimo)`.
pub fn acumular(acumulado: u64, ultimo: u64, atual: Option<u64>) -> (u64, u64) {
    let Some(atual) = atual else {
        return (acumulado, 0);
    };
    let novos = atual.checked_sub(ultimo).unwrap_or(atual);
    (acumulado.saturating_add(novos), atual)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUAS_VAGAS: Regras = Regras {
        max_downloading: 2,
        ratio_target: None,
    };
    const META_1: Regras = Regras {
        max_downloading: 2,
        ratio_target: Some(1.0),
    };

    fn id(numero: u8) -> Id {
        Id([numero; 20])
    }

    fn incompleto(numero: u8, situacao: Situacao, intencao: Intencao) -> Fatos {
        Fatos {
            id: id(numero),
            situacao,
            concluido: false,
            intencao,
            uploaded: 0,
            size: 100,
        }
    }

    fn concluido(numero: u8, situacao: Situacao, intencao: Intencao, uploaded: u64) -> Fatos {
        Fatos {
            concluido: true,
            uploaded,
            ..incompleto(numero, situacao, intencao)
        }
    }

    /// Faz o que o motor faria com as ações.
    fn aplicar(fatos: &mut [Fatos], acoes: &[Acao]) {
        for acao in acoes {
            let (Acao::Iniciar(alvo) | Acao::PausarPelaFila(alvo) | Acao::PausarPelaMeta(alvo)) =
                *acao;
            let torrent = fatos.iter_mut().find(|torrent| torrent.id == alvo).unwrap();
            (torrent.situacao, torrent.intencao) = match acao {
                Acao::Iniciar(_) if torrent.intencao == Intencao::SemearSemMeta => {
                    (Situacao::Ativo, Intencao::SemearSemMeta)
                }
                Acao::Iniciar(_) => (Situacao::Ativo, Intencao::Rodar),
                Acao::PausarPelaFila(_) => (Situacao::Pausado, Intencao::PausadoPelaFila),
                Acao::PausarPelaMeta(_) => (Situacao::Pausado, Intencao::PausadoPelaMeta),
            };
        }
    }

    #[test]
    fn com_quatro_e_duas_vagas_os_dois_primeiros_rodam_e_os_outros_esperam() {
        let mut fatos: Vec<_> = (1..=4)
            .map(|n| incompleto(n, Situacao::Pausado, Intencao::Rodar))
            .collect();
        let acoes = decidir(&fatos, &DUAS_VAGAS);
        assert_eq!(
            acoes,
            [
                Acao::Iniciar(id(1)),
                Acao::Iniciar(id(2)),
                Acao::PausarPelaFila(id(3)),
                Acao::PausarPelaFila(id(4)),
            ]
        );
        aplicar(&mut fatos, &acoes);
        assert_eq!(decidir(&fatos, &DUAS_VAGAS), []);
    }

    #[test]
    fn quando_um_conclui_o_proximo_da_ordem_entra() {
        let fatos = [
            concluido(1, Situacao::Ativo, Intencao::Rodar, 0),
            incompleto(2, Situacao::Ativo, Intencao::Rodar),
            incompleto(3, Situacao::Pausado, Intencao::PausadoPelaFila),
            incompleto(4, Situacao::Pausado, Intencao::PausadoPelaFila),
        ];
        assert_eq!(decidir(&fatos, &DUAS_VAGAS), [Acao::Iniciar(id(3))]);
    }

    #[test]
    fn mover_para_o_topo_troca_quem_roda() {
        let fatos = [
            incompleto(3, Situacao::Pausado, Intencao::PausadoPelaFila),
            incompleto(1, Situacao::Ativo, Intencao::Rodar),
            incompleto(2, Situacao::Ativo, Intencao::Rodar),
        ];
        assert_eq!(
            decidir(&fatos, &DUAS_VAGAS),
            [Acao::Iniciar(id(3)), Acao::PausarPelaFila(id(2))]
        );
    }

    #[test]
    fn pausado_pela_pessoa_nunca_e_tocado_nem_ocupa_vaga() {
        let fatos = [
            incompleto(1, Situacao::Pausado, Intencao::PausadoPelaPessoa),
            concluido(2, Situacao::Pausado, Intencao::PausadoPelaPessoa, 0),
            incompleto(3, Situacao::Ativo, Intencao::Rodar),
            incompleto(4, Situacao::Ativo, Intencao::Rodar),
        ];
        assert_eq!(decidir(&fatos, &DUAS_VAGAS), []);
    }

    #[test]
    fn com_erro_sem_metadados_sem_escolha_e_conferindo_nao_ocupam_vaga() {
        let fatos = [
            incompleto(1, Situacao::Falhou(String::new()), Intencao::Rodar),
            incompleto(2, Situacao::ForaDoMotor(String::new()), Intencao::Rodar),
            incompleto(3, Situacao::SemMetadados, Intencao::Rodar),
            incompleto(4, Situacao::SemEscolha, Intencao::Rodar),
            incompleto(5, Situacao::Conferindo, Intencao::Rodar),
            incompleto(6, Situacao::Ativo, Intencao::Rodar),
            incompleto(7, Situacao::Ativo, Intencao::Rodar),
        ];
        assert_eq!(decidir(&fatos, &DUAS_VAGAS), []);
    }

    #[test]
    fn concluido_semeia_fora_das_vagas() {
        let fatos = [
            incompleto(1, Situacao::Ativo, Intencao::Rodar),
            incompleto(2, Situacao::Ativo, Intencao::Rodar),
            concluido(3, Situacao::Pausado, Intencao::Rodar, 0),
        ];
        assert_eq!(decidir(&fatos, &DUAS_VAGAS), [Acao::Iniciar(id(3))]);
    }

    #[test]
    fn meta_atingida_pausa_uma_vez_e_continua_valendo_por_dez_ciclos() {
        let mut fatos = [concluido(1, Situacao::Ativo, Intencao::Rodar, 100)];
        let acoes = decidir(&fatos, &META_1);
        assert_eq!(acoes, [Acao::PausarPelaMeta(id(1))]);
        aplicar(&mut fatos, &acoes);
        for _ in 0..10 {
            assert_eq!(decidir(&fatos, &META_1), []);
        }
    }

    #[test]
    fn abaixo_da_meta_continua_semeando() {
        let fatos = [concluido(1, Situacao::Ativo, Intencao::Rodar, 99)];
        assert_eq!(decidir(&fatos, &META_1), []);
    }

    #[test]
    fn escolher_mais_arquivos_tira_da_meta_e_volta_para_a_fila() {
        let com_vaga = [incompleto(1, Situacao::Pausado, Intencao::PausadoPelaMeta)];
        assert_eq!(decidir(&com_vaga, &META_1), [Acao::Iniciar(id(1))]);

        let sem_vaga = [
            incompleto(2, Situacao::Ativo, Intencao::Rodar),
            incompleto(3, Situacao::Ativo, Intencao::Rodar),
            incompleto(1, Situacao::Pausado, Intencao::PausadoPelaMeta),
        ];
        assert_eq!(decidir(&sem_vaga, &META_1), [Acao::PausarPelaFila(id(1))]);
    }

    #[test]
    fn retomar_quem_bateu_a_meta_semeia_sem_meta() {
        let mut torrent = concluido(1, Situacao::Pausado, Intencao::PausadoPelaMeta, 100);
        torrent.intencao = ao_retomar(&torrent, &META_1);
        assert_eq!(torrent.intencao, Intencao::SemearSemMeta);
        let mut fatos = [torrent];
        let acoes = decidir(&fatos, &META_1);
        assert_eq!(acoes, [Acao::Iniciar(id(1))]);
        aplicar(&mut fatos, &acoes);
        assert_eq!(decidir(&fatos, &META_1), []);
    }

    #[test]
    fn retomar_quem_a_pessoa_pausou_volta_a_rodar() {
        let torrent = incompleto(1, Situacao::Pausado, Intencao::PausadoPelaPessoa);
        assert_eq!(ao_retomar(&torrent, &META_1), Intencao::Rodar);
    }

    #[test]
    fn subir_ou_tirar_o_alvo_volta_a_semear() {
        let fatos = [concluido(
            1,
            Situacao::Pausado,
            Intencao::PausadoPelaMeta,
            100,
        )];
        let alvo_maior = Regras {
            ratio_target: Some(2.0),
            ..META_1
        };
        for regras in [alvo_maior, DUAS_VAGAS] {
            assert_eq!(decidir(&fatos, &regras), [Acao::Iniciar(id(1))]);
        }
    }

    #[test]
    fn acumulado_soma_so_a_diferenca() {
        assert_eq!(acumular(0, 0, Some(40)), (40, 40));
        assert_eq!(acumular(40, 40, Some(55)), (55, 55));
    }

    #[test]
    fn acumulado_nao_diminui_quando_o_contador_zera_e_recomeca() {
        let leituras = [Some(40), None, None, Some(0), Some(10), Some(3)];
        let (mut acumulado, mut ultimo, mut historico) = (0, 0, Vec::new());
        for atual in leituras {
            (acumulado, ultimo) = acumular(acumulado, ultimo, atual);
            historico.push(acumulado);
        }
        assert_eq!(historico, [40, 40, 40, 40, 50, 53]);
    }
}
