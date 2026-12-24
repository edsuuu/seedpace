//! O estado que a pessoa vê, a partir do que o motor informa e do que ela pediu.

use serde::{Deserialize, Serialize};

use crate::contract::{Id, State};

/// O que o motor informa sobre um torrent agora.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Condition {
    NoMetadata,
    /// Magnet resolvido sem pasta nem arquivos escolhidos.
    NoChoice,
    /// A adição ou a readição falhou: o torrent não está na librqbit.
    NotInEngine(String),
    Checking,
    /// Pausado no meio da conferência. Fica assim até ser retomado.
    CheckInterrupted,
    Active,
    Paused,
    Failed(String),
}

/// O que deve acontecer com o torrent, e por ordem de quem.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Intent {
    #[default]
    Run,
    SeedWithoutTarget,
    PausedByUser,
    PausedByQueue,
    PausedByTarget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    pub id: Id,
    pub condition: Condition,
    /// Todos os arquivos escolhidos chegaram. Só vale em `Active` e `Paused`.
    pub complete: bool,
    pub intent: Intent,
    /// Acumulado de todas as sessões.
    pub uploaded: u64,
    /// Só dos arquivos escolhidos.
    pub size: u64,
}

impl Facts {
    pub fn state(&self) -> State {
        let by_user = self.intent == Intent::PausedByUser;
        match self.condition {
            Condition::NoMetadata => State::FetchingMetadata,
            Condition::NoChoice => State::Stopped,
            Condition::NotInEngine(_) | Condition::Failed(_) => State::Failed,
            Condition::Checking => State::Verifying,
            Condition::Active if self.complete => State::Seeding,
            Condition::Active => State::Downloading,
            Condition::Paused if self.complete => State::Completed,
            Condition::Paused | Condition::CheckInterrupted if by_user => State::Stopped,
            Condition::Paused | Condition::CheckInterrupted => State::Queued,
        }
    }

    pub fn error(&self) -> Option<&str> {
        match &self.condition {
            Condition::NotInEngine(reason) | Condition::Failed(reason) => Some(reason),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Intent::*;

    const ALL: [Intent; 5] = [
        Run,
        SeedWithoutTarget,
        PausedByUser,
        PausedByQueue,
        PausedByTarget,
    ];

    fn check(
        condition: Condition,
        complete: bool,
        intents: impl IntoIterator<Item = Intent>,
        expected: State,
    ) {
        for intent in intents {
            let facts = Facts {
                id: Id([1; 20]),
                condition: condition.clone(),
                complete,
                intent,
                uploaded: 0,
                size: 10,
            };
            assert_eq!(facts.state(), expected, "{facts:?}");
        }
    }

    #[test]
    fn magnet_without_metadata() {
        check(Condition::NoMetadata, false, ALL, State::FetchingMetadata);
    }

    #[test]
    fn resolved_magnet_without_choice() {
        check(Condition::NoChoice, false, ALL, State::Stopped);
    }

    #[test]
    fn not_in_engine() {
        check(
            Condition::NotInEngine("disco".into()),
            false,
            ALL,
            State::Failed,
        );
    }

    #[test]
    fn check_running() {
        check(Condition::Checking, false, ALL, State::Verifying);
    }

    #[test]
    fn check_interrupted_by_user() {
        let condition = Condition::CheckInterrupted;
        check(condition, false, [PausedByUser], State::Stopped);
    }

    #[test]
    fn check_interrupted_by_queue_or_target() {
        let condition = Condition::CheckInterrupted;
        check(
            condition,
            false,
            [PausedByQueue, PausedByTarget],
            State::Queued,
        );
    }

    #[test]
    fn active() {
        check(Condition::Active, false, ALL, State::Downloading);
        check(Condition::Active, true, ALL, State::Seeding);
    }

    #[test]
    fn paused_incomplete() {
        let condition = Condition::Paused;
        check(condition.clone(), false, [PausedByUser], State::Stopped);
        check(
            condition,
            false,
            [PausedByQueue, PausedByTarget],
            State::Queued,
        );
    }

    #[test]
    fn paused_incomplete_before_the_queue_decides() {
        check(
            Condition::Paused,
            false,
            [Run, SeedWithoutTarget],
            State::Queued,
        );
    }

    #[test]
    fn paused_complete() {
        check(Condition::Paused, true, ALL, State::Completed);
    }

    #[test]
    fn engine_failure() {
        check(
            Condition::Failed("sem espaço".into()),
            false,
            ALL,
            State::Failed,
        );
    }
}
