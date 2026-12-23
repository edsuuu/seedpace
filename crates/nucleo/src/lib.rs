//! Domínio do Correnteza. Só funções puras e dados: a única dependência é o `serde`.

pub mod caminho;
pub mod contrato;
pub mod estado;
pub mod fila;
pub mod formato;

pub use contrato::*;
