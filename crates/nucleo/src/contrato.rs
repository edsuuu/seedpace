//! Tipos que cruzam as bordas entre motor, tela e linha de comando.

use std::{
    fmt,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    path::PathBuf,
    str::FromStr,
    time::Duration,
};

use serde::{Deserialize, Serialize};

/// Info hash do torrent. Não muda entre sessões.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct Id(pub [u8; 20]);

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for Id {
    type Err = String;

    fn from_str(texto: &str) -> Result<Self, Self::Err> {
        let invalido = || format!("\"{texto}\" não é um info hash de 40 dígitos hexadecimais");
        if texto.len() != 40 || !texto.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(invalido());
        }
        let mut bytes = [0; 20];
        for (indice, byte) in bytes.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&texto[indice * 2..indice * 2 + 2], 16)
                .map_err(|_| invalido())?;
        }
        Ok(Self(bytes))
    }
}

impl From<Id> for String {
    fn from(id: Id) -> Self {
        id.to_string()
    }
}

impl TryFrom<String> for Id {
    type Error = String;

    fn try_from(texto: String) -> Result<Self, Self::Error> {
        texto.parse()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fonte {
    Arquivo(PathBuf),
    Magnet(String),
    /// Magnet que já está na lista e já tem os metadados.
    Pendente(Id),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Previa {
    pub id: Id,
    pub nome: String,
    pub total: u64,
    /// Subpasta do torrent. `None` quando o torrent é um arquivo solto.
    pub raiz: Option<String>,
    pub arquivos: Vec<ArquivoPrevia>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArquivoPrevia {
    /// Posição no torrent. Pode pular números: arquivo de preenchimento não aparece.
    pub indice: usize,
    /// Relativo à raiz do torrent.
    pub caminho: PathBuf,
    pub tamanho: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Adicao {
    pub pasta: PathBuf,
    /// Índices de `ArquivoPrevia`. `None` baixa tudo.
    pub arquivos: Option<Vec<usize>>,
    pub parado: bool,
    pub no_topo: bool,
    /// A pessoa confirmou que os arquivos que já estão no destino são deste torrent.
    pub usar_existentes: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Estado {
    BuscandoMetadados,
    Verificando,
    Baixando,
    Semeando,
    NaFila,
    Parado,
    Concluido,
    ComErro,
}

impl fmt::Display for Estado {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(match self {
            Self::BuscandoMetadados => "buscando metadados",
            Self::Verificando => "verificando",
            Self::Baixando => "baixando",
            Self::Semeando => "semeando",
            Self::NaFila => "na fila",
            Self::Parado => "parado",
            Self::Concluido => "concluído",
            Self::ComErro => "com erro",
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Resumo {
    pub id: Id,
    pub nome: String,
    /// Destino final, já com a subpasta do torrent.
    pub pasta: PathBuf,
    pub estado: Estado,
    pub erro: Option<String>,
    /// Magnet resolvido sem pasta nem arquivos escolhidos.
    pub aguarda_escolha: bool,
    /// Só dos arquivos escolhidos.
    pub tamanho: u64,
    pub baixado: u64,
    /// Acumulado: não zera ao pausar nem ao reabrir.
    pub enviado: u64,
    /// Bytes por segundo.
    pub descida: u64,
    /// Bytes por segundo.
    pub subida: u64,
    pub resta: Option<Duration>,
    pub pares: u32,
    pub ordem: u32,
    /// Mapa de pedaços reduzido a 48 células, de 0 a 255. Vazio enquanto o motor não tem o mapa.
    pub canal: Vec<u8>,
    /// Segundos Unix.
    pub adicionado_em: u64,
    /// Segundos Unix.
    pub concluido_em: Option<u64>,
}

impl Resumo {
    /// De 0 a 1.
    pub fn progresso(&self) -> f32 {
        if self.tamanho == 0 {
            return 0.0;
        }
        (self.baixado as f64 / self.tamanho as f64).min(1.0) as f32
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Retrato {
    /// Cresce a cada publicação.
    pub serie: u64,
    pub torrents: Vec<Resumo>,
    pub descida: u64,
    pub subida: u64,
    pub config: Config,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Detalhe {
    pub arquivos: Vec<ArquivoDetalhe>,
    /// Um valor por célula do canal grande, de 0 a 255.
    pub pedacos: Vec<u8>,
    pub total_pedacos: u32,
    pub tamanho_pedaco: u32,
    pub trackers: u32,
    pub magnet: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArquivoDetalhe {
    pub indice: usize,
    pub caminho: PathBuf,
    pub tamanho: u64,
    pub baixado: u64,
    pub escolhido: bool,
    /// Já estava no destino antes de adicionar. "Remover apagando" o leva se estiver escolhido e não
    /// toca nele se estiver fora da escolha.
    pub ja_existia: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub pasta_padrao: PathBuf,
    pub max_baixando: u32,
    /// Bytes por segundo.
    pub limite_descida: Option<u32>,
    /// Bytes por segundo.
    pub limite_subida: Option<u32>,
    pub alvo_ratio: Option<f32>,
    pub rede: Rede,
    pub tema: Tema,
    pub reduzir_movimento: bool,
}

impl Config {
    pub fn nova(pasta_padrao: PathBuf, rede: Rede) -> Self {
        Self {
            pasta_padrao,
            max_baixando: 3,
            limite_descida: None,
            limite_subida: None,
            alvo_ratio: None,
            rede,
            tema: Tema::Escuro,
            reduzir_movimento: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rede {
    pub escuta: IpAddr,
    /// Zero deixa o sistema sortear.
    pub porta: u16,
    pub dht: bool,
    pub lsd: bool,
    pub upnp: bool,
}

impl Rede {
    /// UPnP fica desligado porque mexe no roteador da pessoa.
    pub fn publica(porta: u16) -> Self {
        Self {
            escuta: Ipv6Addr::UNSPECIFIED.into(),
            porta,
            dht: true,
            lsd: true,
            upnp: false,
        }
    }

    /// Para teste e demonstração: nada sai desta máquina. Com a escuta em loopback, o motor também
    /// ignora os trackers e os pares de fora.
    pub fn so_local(porta: u16) -> Self {
        Self {
            escuta: Ipv4Addr::LOCALHOST.into(),
            porta,
            dht: false,
            lsd: false,
            upnp: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tema {
    #[default]
    Escuro,
    Claro,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Erro {
    NaoEncontrado(Id),
    EstadoEmUso,
    TorrentInvalido(String),
    CaminhoRecusado {
        nome: String,
        motivo: String,
    },
    /// Só segue com `Adicao::usar_existentes`.
    DestinoOcupado {
        existentes: Vec<PathBuf>,
    },
    /// O arquivo no disco é maior que o do torrent e seria cortado: nunca segue.
    ArquivoMaior {
        caminho: PathBuf,
    },
    /// O caminho pertence a outro torrent da lista: nunca segue.
    DestinoDeOutro {
        caminho: PathBuf,
        de: Id,
    },
    /// Caminho e motivo de cada arquivo que ficou.
    NaoApagados {
        restaram: Vec<(PathBuf, String)>,
    },
    Disco(String),
    Motor(String),
}

impl fmt::Display for Erro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NaoEncontrado(id) => write!(f, "o torrent {id} não está na lista"),
            Self::EstadoEmUso => {
                f.write_str("o Correnteza já está aberto com esta pasta de estado")
            }
            Self::TorrentInvalido(motivo) => write!(f, "torrent inválido: {motivo}"),
            Self::CaminhoRecusado { nome, motivo } => {
                write!(f, "torrent recusado: o nome {nome:?} {motivo}")
            }
            Self::DestinoOcupado { existentes } => {
                f.write_str("já existem arquivos com esses nomes no destino:")?;
                existentes
                    .iter()
                    .try_for_each(|caminho| write!(f, "\n  {}", caminho.display()))
            }
            Self::ArquivoMaior { caminho } => write!(
                f,
                "{} já existe e é maior que o arquivo do torrent; escolha outra pasta",
                caminho.display()
            ),
            Self::DestinoDeOutro { caminho, de } => write!(
                f,
                "{} já é usado pelo torrent {de}; escolha outra pasta",
                caminho.display()
            ),
            Self::NaoApagados { restaram } => {
                f.write_str("estes arquivos não foram apagados:")?;
                restaram.iter().try_for_each(|(caminho, motivo)| {
                    write!(f, "\n  {}: {motivo}", caminho.display())
                })
            }
            Self::Disco(motivo) => write!(f, "erro de disco: {motivo}"),
            Self::Motor(motivo) => write!(f, "erro no motor: {motivo}"),
        }
    }
}

impl std::error::Error for Erro {}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "00ff4a5b6c7d8e9f000102030405060708090a0b";

    #[test]
    fn id_vai_e_volta_do_texto() {
        assert_eq!(HASH.parse::<Id>().unwrap().to_string(), HASH);
    }

    #[test]
    fn id_recusa_tamanho_errado_sinal_e_letra_acentuada() {
        for ruim in ["", "00ff", &HASH.replace('4', "+"), &"é".repeat(20)] {
            assert!(ruim.parse::<Id>().is_err(), "{ruim}");
        }
    }

    #[test]
    fn rede_so_local_nao_descobre_pares_fora_da_maquina() {
        let rede = Rede::so_local(4251);
        assert!(rede.escuta.is_loopback() && !rede.dht && !rede.lsd && !rede.upnp);
    }
}
