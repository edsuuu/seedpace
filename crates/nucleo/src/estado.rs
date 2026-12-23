//! O estado que a pessoa vê, a partir do que o motor informa e do que ela pediu.

use serde::{Deserialize, Serialize};

use crate::contrato::{Estado, Id};

/// O que o motor informa sobre um torrent agora.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Situacao {
    SemMetadados,
    /// Magnet resolvido sem pasta nem arquivos escolhidos.
    SemEscolha,
    /// A adição ou a readição falhou: o torrent não está na librqbit.
    ForaDoMotor(String),
    Conferindo,
    /// Pausado no meio da conferência. Fica assim até ser retomado.
    ConferenciaInterrompida,
    Ativo,
    Pausado,
    Falhou(String),
}

/// O que deve acontecer com o torrent, e por ordem de quem.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Intencao {
    #[default]
    Rodar,
    SemearSemMeta,
    PausadoPelaPessoa,
    PausadoPelaFila,
    PausadoPelaMeta,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fatos {
    pub id: Id,
    pub situacao: Situacao,
    /// Todos os arquivos escolhidos chegaram. Só vale em `Ativo` e `Pausado`.
    pub concluido: bool,
    pub intencao: Intencao,
    /// Acumulado de todas as sessões.
    pub enviado: u64,
    /// Só dos arquivos escolhidos.
    pub tamanho: u64,
}

impl Fatos {
    pub fn estado(&self) -> Estado {
        let pela_pessoa = self.intencao == Intencao::PausadoPelaPessoa;
        match self.situacao {
            Situacao::SemMetadados => Estado::BuscandoMetadados,
            Situacao::SemEscolha => Estado::Parado,
            Situacao::ForaDoMotor(_) | Situacao::Falhou(_) => Estado::ComErro,
            Situacao::Conferindo => Estado::Verificando,
            Situacao::Ativo if self.concluido => Estado::Semeando,
            Situacao::Ativo => Estado::Baixando,
            Situacao::Pausado if self.concluido => Estado::Concluido,
            Situacao::Pausado | Situacao::ConferenciaInterrompida if pela_pessoa => Estado::Parado,
            Situacao::Pausado | Situacao::ConferenciaInterrompida => Estado::NaFila,
        }
    }

    pub fn erro(&self) -> Option<&str> {
        match &self.situacao {
            Situacao::ForaDoMotor(motivo) | Situacao::Falhou(motivo) => Some(motivo),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Intencao::*;

    const TODAS: [Intencao; 5] = [
        Rodar,
        SemearSemMeta,
        PausadoPelaPessoa,
        PausadoPelaFila,
        PausadoPelaMeta,
    ];

    fn confere(
        situacao: Situacao,
        concluido: bool,
        intencoes: impl IntoIterator<Item = Intencao>,
        esperado: Estado,
    ) {
        for intencao in intencoes {
            let fatos = Fatos {
                id: Id([1; 20]),
                situacao: situacao.clone(),
                concluido,
                intencao,
                enviado: 0,
                tamanho: 10,
            };
            assert_eq!(fatos.estado(), esperado, "{fatos:?}");
        }
    }

    #[test]
    fn magnet_sem_metadados() {
        confere(
            Situacao::SemMetadados,
            false,
            TODAS,
            Estado::BuscandoMetadados,
        );
    }

    #[test]
    fn magnet_resolvido_sem_escolha() {
        confere(Situacao::SemEscolha, false, TODAS, Estado::Parado);
    }

    #[test]
    fn fora_do_motor() {
        confere(
            Situacao::ForaDoMotor("disco".into()),
            false,
            TODAS,
            Estado::ComErro,
        );
    }

    #[test]
    fn conferencia_rodando() {
        confere(Situacao::Conferindo, false, TODAS, Estado::Verificando);
    }

    #[test]
    fn conferencia_interrompida_pela_pessoa() {
        let situacao = Situacao::ConferenciaInterrompida;
        confere(situacao, false, [PausadoPelaPessoa], Estado::Parado);
    }

    #[test]
    fn conferencia_interrompida_pela_fila_ou_pela_meta() {
        let situacao = Situacao::ConferenciaInterrompida;
        confere(
            situacao,
            false,
            [PausadoPelaFila, PausadoPelaMeta],
            Estado::NaFila,
        );
    }

    #[test]
    fn ativo() {
        confere(Situacao::Ativo, false, TODAS, Estado::Baixando);
        confere(Situacao::Ativo, true, TODAS, Estado::Semeando);
    }

    #[test]
    fn pausado_incompleto() {
        let situacao = Situacao::Pausado;
        confere(situacao.clone(), false, [PausadoPelaPessoa], Estado::Parado);
        confere(
            situacao,
            false,
            [PausadoPelaFila, PausadoPelaMeta],
            Estado::NaFila,
        );
    }

    #[test]
    fn pausado_incompleto_antes_de_a_fila_decidir() {
        confere(
            Situacao::Pausado,
            false,
            [Rodar, SemearSemMeta],
            Estado::NaFila,
        );
    }

    #[test]
    fn pausado_concluido() {
        confere(Situacao::Pausado, true, TODAS, Estado::Concluido);
    }

    #[test]
    fn falha_do_motor() {
        confere(
            Situacao::Falhou("sem espaço".into()),
            false,
            TODAS,
            Estado::ComErro,
        );
    }
}
