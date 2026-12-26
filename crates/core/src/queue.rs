//! Quem baixa, quem espera e quem para de semear.

use crate::{
    contract::Id,
    state::{Condition, Facts, Intent},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    pub max_downloading: u32,
    pub ratio_target: Option<f32>,
}

/// O motor aplica com `pause`/`unpause` e grava a intenção correspondente:
/// `Start` vira `Run` (ou mantém `SeedWithoutTarget`) e as pausas viram a pausa de mesmo nome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Start(Id),
    PauseForQueue(Id),
    PauseForTarget(Id),
}

/// `facts` vem na ordem da fila. Só devolve o que muda: aplicado o resultado, a próxima
/// chamada com os mesmos torrents volta vazia.
///
/// Quem está conferindo não ocupa vaga nem recebe ação, porque ainda não se sabe se está completo.
pub fn decide(facts: &[Facts], rules: &Rules) -> Vec<Action> {
    let mut slots = rules.max_downloading;
    let mut actions = Vec::new();
    for torrent in facts {
        if torrent.intent == Intent::PausedByUser {
            continue;
        }
        let active = match torrent.condition {
            Condition::Active => true,
            Condition::Paused | Condition::CheckInterrupted => false,
            _ => continue,
        };
        let (should_run, pause, reason) = if torrent.complete {
            let stop =
                torrent.intent != Intent::SeedWithoutTarget && target_reached(torrent, rules);
            (
                !stop,
                Action::PauseForTarget(torrent.id),
                Intent::PausedByTarget,
            )
        } else {
            let has_slot = slots > 0;
            slots = slots.saturating_sub(1);
            (
                has_slot,
                Action::PauseForQueue(torrent.id),
                Intent::PausedByQueue,
            )
        };
        if should_run && !active {
            actions.push(Action::Start(torrent.id));
        }
        if !should_run && (active || torrent.intent != reason) {
            actions.push(pause);
        }
    }
    actions
}

/// A intenção depois que a pessoa manda retomar. Quem já bateu a meta semeia sem meta;
/// sem isso a fila pausaria de novo e o botão não faria nada.
pub fn on_resume(torrent: &Facts, rules: &Rules) -> Intent {
    if torrent.complete && target_reached(torrent, rules) {
        return Intent::SeedWithoutTarget;
    }
    Intent::Run
}

fn target_reached(torrent: &Facts, rules: &Rules) -> bool {
    let Some(target) = rules.ratio_target else {
        return false;
    };
    torrent.size > 0 && torrent.uploaded as f64 / torrent.size as f64 >= f64::from(target)
}

/// Soma o enviado por diferenças, porque o contador da librqbit recomeça a cada retomada.
/// `current` é `None` quando o torrent não está ativo. Devolve o novo `(accumulated, last)`.
pub fn accumulate(accumulated: u64, last: u64, current: Option<u64>) -> (u64, u64) {
    let Some(current) = current else {
        return (accumulated, 0);
    };
    let added = current.checked_sub(last).unwrap_or(current);
    (accumulated.saturating_add(added), current)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO_SLOTS: Rules = Rules {
        max_downloading: 2,
        ratio_target: None,
    };
    const TARGET_1: Rules = Rules {
        max_downloading: 2,
        ratio_target: Some(1.0),
    };

    fn id(number: u8) -> Id {
        Id([number; 20])
    }

    fn incomplete(number: u8, condition: Condition, intent: Intent) -> Facts {
        Facts {
            id: id(number),
            condition,
            complete: false,
            intent,
            uploaded: 0,
            size: 100,
        }
    }

    fn complete(number: u8, condition: Condition, intent: Intent, uploaded: u64) -> Facts {
        Facts {
            complete: true,
            uploaded,
            ..incomplete(number, condition, intent)
        }
    }

    /// Faz o que o motor faria com as ações.
    fn apply(facts: &mut [Facts], actions: &[Action]) {
        for action in actions {
            let (Action::Start(target)
            | Action::PauseForQueue(target)
            | Action::PauseForTarget(target)) = *action;
            let torrent = facts
                .iter_mut()
                .find(|torrent| torrent.id == target)
                .unwrap();
            (torrent.condition, torrent.intent) = match action {
                Action::Start(_) if torrent.intent == Intent::SeedWithoutTarget => {
                    (Condition::Active, Intent::SeedWithoutTarget)
                }
                Action::Start(_) => (Condition::Active, Intent::Run),
                Action::PauseForQueue(_) => (Condition::Paused, Intent::PausedByQueue),
                Action::PauseForTarget(_) => (Condition::Paused, Intent::PausedByTarget),
            };
        }
    }

    #[test]
    fn with_four_and_two_slots_the_first_two_run_and_the_others_wait() {
        let mut facts: Vec<_> = (1..=4)
            .map(|n| incomplete(n, Condition::Paused, Intent::Run))
            .collect();
        let actions = decide(&facts, &TWO_SLOTS);
        assert_eq!(
            actions,
            [
                Action::Start(id(1)),
                Action::Start(id(2)),
                Action::PauseForQueue(id(3)),
                Action::PauseForQueue(id(4)),
            ]
        );
        apply(&mut facts, &actions);
        assert_eq!(decide(&facts, &TWO_SLOTS), []);
    }

    #[test]
    fn when_one_completes_the_next_in_order_enters() {
        let facts = [
            complete(1, Condition::Active, Intent::Run, 0),
            incomplete(2, Condition::Active, Intent::Run),
            incomplete(3, Condition::Paused, Intent::PausedByQueue),
            incomplete(4, Condition::Paused, Intent::PausedByQueue),
        ];
        assert_eq!(decide(&facts, &TWO_SLOTS), [Action::Start(id(3))]);
    }

    #[test]
    fn moving_to_the_top_changes_who_runs() {
        let facts = [
            incomplete(3, Condition::Paused, Intent::PausedByQueue),
            incomplete(1, Condition::Active, Intent::Run),
            incomplete(2, Condition::Active, Intent::Run),
        ];
        assert_eq!(
            decide(&facts, &TWO_SLOTS),
            [Action::Start(id(3)), Action::PauseForQueue(id(2))]
        );
    }

    #[test]
    fn paused_by_user_is_never_touched_and_takes_no_slot() {
        let facts = [
            incomplete(1, Condition::Paused, Intent::PausedByUser),
            complete(2, Condition::Paused, Intent::PausedByUser, 0),
            incomplete(3, Condition::Active, Intent::Run),
            incomplete(4, Condition::Active, Intent::Run),
        ];
        assert_eq!(decide(&facts, &TWO_SLOTS), []);
    }

    #[test]
    fn failed_without_metadata_without_choice_and_checking_take_no_slot() {
        let facts = [
            incomplete(1, Condition::Failed(String::new()), Intent::Run),
            incomplete(2, Condition::NotInEngine(String::new()), Intent::Run),
            incomplete(3, Condition::NoMetadata, Intent::Run),
            incomplete(4, Condition::NoChoice, Intent::Run),
            incomplete(5, Condition::Checking, Intent::Run),
            incomplete(6, Condition::Active, Intent::Run),
            incomplete(7, Condition::Active, Intent::Run),
        ];
        assert_eq!(decide(&facts, &TWO_SLOTS), []);
    }

    #[test]
    fn completed_seeds_outside_the_slots() {
        let facts = [
            incomplete(1, Condition::Active, Intent::Run),
            incomplete(2, Condition::Active, Intent::Run),
            complete(3, Condition::Paused, Intent::Run, 0),
        ];
        assert_eq!(decide(&facts, &TWO_SLOTS), [Action::Start(id(3))]);
    }

    #[test]
    fn reached_target_pauses_once_and_holds_for_ten_ticks() {
        let mut facts = [complete(1, Condition::Active, Intent::Run, 100)];
        let actions = decide(&facts, &TARGET_1);
        assert_eq!(actions, [Action::PauseForTarget(id(1))]);
        apply(&mut facts, &actions);
        for _ in 0..10 {
            assert_eq!(decide(&facts, &TARGET_1), []);
        }
    }

    #[test]
    fn below_the_target_keeps_seeding() {
        let facts = [complete(1, Condition::Active, Intent::Run, 99)];
        assert_eq!(decide(&facts, &TARGET_1), []);
    }

    #[test]
    fn selecting_more_files_leaves_the_target_and_returns_to_the_queue() {
        let with_slot = [incomplete(1, Condition::Paused, Intent::PausedByTarget)];
        assert_eq!(decide(&with_slot, &TARGET_1), [Action::Start(id(1))]);

        let no_slot = [
            incomplete(2, Condition::Active, Intent::Run),
            incomplete(3, Condition::Active, Intent::Run),
            incomplete(1, Condition::Paused, Intent::PausedByTarget),
        ];
        assert_eq!(decide(&no_slot, &TARGET_1), [Action::PauseForQueue(id(1))]);
    }

    #[test]
    fn resuming_one_that_hit_the_target_seeds_without_target() {
        let mut torrent = complete(1, Condition::Paused, Intent::PausedByTarget, 100);
        torrent.intent = on_resume(&torrent, &TARGET_1);
        assert_eq!(torrent.intent, Intent::SeedWithoutTarget);
        let mut facts = [torrent];
        let actions = decide(&facts, &TARGET_1);
        assert_eq!(actions, [Action::Start(id(1))]);
        apply(&mut facts, &actions);
        assert_eq!(decide(&facts, &TARGET_1), []);
    }

    #[test]
    fn resuming_one_the_user_paused_runs_again() {
        let torrent = incomplete(1, Condition::Paused, Intent::PausedByUser);
        assert_eq!(on_resume(&torrent, &TARGET_1), Intent::Run);
    }

    #[test]
    fn raising_or_removing_the_target_seeds_again() {
        let facts = [complete(1, Condition::Paused, Intent::PausedByTarget, 100)];
        let higher_target = Rules {
            ratio_target: Some(2.0),
            ..TARGET_1
        };
        for rules in [higher_target, TWO_SLOTS] {
            assert_eq!(decide(&facts, &rules), [Action::Start(id(1))]);
        }
    }

    #[test]
    fn accumulated_adds_only_the_difference() {
        assert_eq!(accumulate(0, 0, Some(40)), (40, 40));
        assert_eq!(accumulate(40, 40, Some(55)), (55, 55));
    }

    #[test]
    fn accumulated_never_drops_when_the_counter_resets() {
        let readings = [Some(40), None, None, Some(0), Some(10), Some(3)];
        let (mut accumulated, mut last, mut history) = (0, 0, Vec::new());
        for current in readings {
            (accumulated, last) = accumulate(accumulated, last, current);
            history.push(accumulated);
        }
        assert_eq!(history, [40, 40, 40, 40, 50, 53]);
    }
}
