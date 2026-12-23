//! Domínio do Correnteza. Só funções puras e dados: as únicas dependências são o `serde` e a tabela Unicode do `icu_normalizer`.

pub mod caminho;
pub mod contrato;
pub mod estado;
pub mod fila;
pub mod formato;

pub use contrato::*;
