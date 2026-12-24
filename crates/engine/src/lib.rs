//! Motor do Seedpace. A janela e a linha de comando usam a mesma API: [`Engine`].

mod control;
mod destination;
mod engine;
mod rqbit;
mod store;

pub use destination::real_path;
pub use engine::{Engine, default_state_dir, magnet_id, preview_file};
pub use rqbit::create;
pub use store::last_snapshot;

// O apoio dos testes de rede usa a crate pelo nome; os testes de dentro dela também o usam.
#[cfg(test)]
extern crate self as seedpace_engine;
