//! Motor do Correnteza. A janela e a linha de comando usam a mesma API: [`Motor`].

mod controle;
mod destino;
mod guarda;
mod motor;
mod rqbit;

pub use guarda::ultimo_retrato;
pub use motor::{Motor, id_do_magnet, pasta_estado_padrao, previa_do_arquivo};
pub use rqbit::criar;

// O apoio dos testes de rede usa a crate pelo nome; os testes de dentro dela também o usam.
#[cfg(test)]
extern crate self as correnteza_motor;
