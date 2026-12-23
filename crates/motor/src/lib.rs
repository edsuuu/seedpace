//! Motor do Correnteza. A janela e a linha de comando usam a mesma API: [`Motor`].

mod controle;
mod destino;
mod guarda;
mod motor;
mod rqbit;

pub use guarda::ultimo_retrato;
pub use motor::{Motor, id_do_magnet, pasta_estado_padrao, previa_do_arquivo};
pub use rqbit::criar;
