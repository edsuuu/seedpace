//! Domínio do Seedpace. Só funções puras e dados: as únicas dependências são o `serde` e a tabela Unicode do `icu_normalizer`.

pub mod contract;
pub mod format;
pub mod path;
pub mod queue;
pub mod state;

pub use contract::*;
