//! O estado que a pessoa vê, a partir do que o motor informa e do que ela pediu.

use serde::{Deserialize, Serialize};

use crate::contrato::{Id, State};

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
    pub uploaded: u64,
    /// Só dos arquivos escolhidos.
    pub size: u64,
}

impl Fatos {
    pub fn state(&self) -> State {
        let pela_pessoa = self.intencao == Intencao::PausadoPelaPessoa;
        match self.situacao {
            Situacao::SemMetadados => State::FetchingMetadata,
            Situacao::SemEscolha => State::Stopped,
            Situacao::ForaDoMotor(_) | Situacao::Falhou(_) => State::Failed,
            Situacao::Conferindo => State::Verifying,
            Situacao::Ativo if self.concluido => State::Seeding,
            Situacao::Ativo => State::Downloading,
            Situacao::Pausado if self.concluido => State::Completed,
            Situacao::Pausado | Situacao::ConferenciaInterrompida if pela_pessoa => State::Stopped,
            Situacao::Pausado | Situacao::ConferenciaInterrompida => State::Queued,
        }
    }

    pub fn error(&self) -> Option<&str> {
        match &self.situacao {
            Situacao::ForaDoMotor(reason) | Situacao::Falhou(reason) => Some(reason),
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
        esperado: State,
    ) {
        for intencao in intencoes {
            let fatos = Fatos {
                id: Id([1; 20]),
                situacao: situacao.clone(),
                concluido,
                intencao,
                uploaded: 0,
                size: 10,
            };
            assert_eq!(fatos.state(), esperado, "{fatos:?}");
        }
    }

    #[test]
    fn magnet_sem_metadados() {
        confere(
            Situacao::SemMetadados,
            false,
            TODAS,
            State::FetchingMetadata,
        );
    }

    #[test]
    fn magnet_resolvido_sem_escolha() {
        confere(Situacao::SemEscolha, false, TODAS, State::Stopped);
    }

    #[test]
    fn fora_do_motor() {
        confere(
            Situacao::ForaDoMotor("disco".into()),
            false,
            TODAS,
            State::Failed,
        );
    }

    #[test]
    fn conferencia_rodando() {
        confere(Situacao::Conferindo, false, TODAS, State::Verifying);
    }

    #[test]
    fn conferencia_interrompida_pela_pessoa() {
        let situacao = Situacao::ConferenciaInterrompida;
        confere(situacao, false, [PausadoPelaPessoa], State::Stopped);
    }

    #[test]
    fn conferencia_interrompida_pela_fila_ou_pela_meta() {
        let situacao = Situacao::ConferenciaInterrompida;
        confere(
            situacao,
            false,
            [PausadoPelaFila, PausadoPelaMeta],
            State::Queued,
        );
    }

    #[test]
    fn ativo() {
        confere(Situacao::Ativo, false, TODAS, State::Downloading);
        confere(Situacao::Ativo, true, TODAS, State::Seeding);
    }

    #[test]
    fn pausado_incompleto() {
        let situacao = Situacao::Pausado;
        confere(situacao.clone(), false, [PausadoPelaPessoa], State::Stopped);
        confere(
            situacao,
            false,
            [PausadoPelaFila, PausadoPelaMeta],
            State::Queued,
        );
    }

    #[test]
    fn pausado_incompleto_antes_de_a_fila_decidir() {
        confere(
            Situacao::Pausado,
            false,
            [Rodar, SemearSemMeta],
            State::Queued,
        );
    }

    #[test]
    fn pausado_concluido() {
        confere(Situacao::Pausado, true, TODAS, State::Completed);
    }

    #[test]
    fn falha_do_motor() {
        confere(
            Situacao::Falhou("sem espaço".into()),
            false,
            TODAS,
            State::Failed,
        );
    }
}
