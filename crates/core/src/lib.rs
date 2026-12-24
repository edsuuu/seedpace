//! Domínio do Seedpace. Só funções puras e dados: as únicas dependências são o `serde` e a tabela Unicode do `icu_normalizer`.

pub mod contrato;
pub mod fila;
pub mod formato;
pub mod path;
pub mod state;

pub use contrato::*;
