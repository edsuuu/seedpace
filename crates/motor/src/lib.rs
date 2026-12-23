//! Motor do Correnteza. A janela e a linha de comando usam a mesma API: [`Motor`].

mod controle;
mod destino;
mod guarda;
mod motor;
mod rqbit;

pub use motor::{Motor, pasta_estado_padrao};
pub use rqbit::criar;
