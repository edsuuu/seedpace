# Correnteza: arquitetura

Stack: Rust 1.97.1 (edição 2024), motor `librqbit` 9.1.0 (Apache-2.0) sobre `tokio` 1.55.0, interface em `egui`/`eframe` 0.38.1 (MIT ou Apache-2.0), testes de tela com `egui_kittest` 0.38.1. Versões conferidas no crates.io em 23/12/2026 e travadas com `=` no `Cargo.toml` da raiz. Licença do projeto: Apache-2.0.

As duas escolhas caras (motor e biblioteca de interface) foram medidas antes do plano. Fontes, comandos e saídas em `docs/prototipos/README.md`.

## Módulos

```
crates/nucleo   correnteza-nucleo   domínio puro: sem rede, disco, relógio, tokio nem librqbit
  contrato      tipos que cruzam as bordas: Fonte, Previa, Adicao, Resumo, Retrato, Detalhe, Config, Erro
  estado        Fatos do motor + intenção da pessoa -> Estado (os 8)
  fila          Fatos + regras -> Acoes (iniciar, pausar pela fila, pausar pela meta de ratio)
  caminho       valida cada nome de arquivo do torrent contra a pasta escolhida
  formato       bytes, velocidade, tempo restante, ratio; leitura de "2M", "500K"
crates/motor    correnteza-motor    borda: librqbit, disco e relógio
  rqbit         único arquivo que importa a librqbit: sessão, adicionar, listar, fatos, mapa de pedaços
  guarda        estado próprio em JSON com gravação atômica, cópia .bak e trava de instância
  controle      laço de 500 ms: lê fatos, chama nucleo::fila, aplica, publica o Retrato
  motor         API pública (struct Motor), a mesma para o CLI e para a janela
  tests/apoio   tracker HTTP de teste, gerador de arquivos, portas 4250 a 4259
  examples/demo semeador e tracker locais com conteúdo de exemplo, para o README, os prints e o vídeo
crates/cli      correnteza-cli      binário `correnteza`
crates/tela     correnteza-tela     biblioteca egui: tema, fontes, componentes e telas. Depende só do nucleo
crates/app      correnteza-app      binário da janela: eframe, ponte com o motor, --print, --filme, --fumaca
assets/         fontes e ícones com as licenças
site/           página estática, sem build
```

Dependência aponta para dentro: `app` conhece `tela` e `motor`; `cli` conhece `motor`; `tela` e `motor` conhecem `nucleo`; `nucleo` não conhece ninguém. O `Cargo.toml` do `nucleo` só tem `serde`: a pureza é garantida pelo compilador, não por convenção.

Não há trait `Motor`. A tela é função do `Retrato` (dado puro) e devolve pedidos (enum puro); por isso é testada com retratos montados à mão, sem implementação falsa de nada.

### Contrato (congelado na T1)

```rust
pub enum Fonte { Arquivo(PathBuf), Magnet(String) }
pub struct Previa { id: Id, nome: String, total: u64, arquivos: Vec<ArquivoPrevia> }   // caminho relativo e tamanho
pub struct Adicao { pasta: PathBuf, arquivos: Option<Vec<usize>>, parado: bool, no_topo: bool }
pub enum Estado { BuscandoMetadados, Verificando, Baixando, Semeando, NaFila, Parado, Concluido, ComErro }
pub struct Resumo {
    id: Id,                     // info hash em hexadecimal: estável entre sessões
    nome: String, pasta: PathBuf, estado: Estado, erro: Option<String>,
    tamanho: u64,               // só dos arquivos escolhidos
    baixado: u64, enviado: u64, // enviado é o acumulado entre sessões
    descida: u64, subida: u64,  // bytes por segundo
    resta: Option<Duration>, pares: u32, ordem: u32,
    canal: Vec<u8>,             // mapa de pedaços reduzido a 48 células: quanto de cada uma já chegou, de 0 a 255
    adicionado_em: u64, concluido_em: Option<u64>,   // segundos Unix
}
pub struct Retrato { serie: u64, torrents: Vec<Resumo>, descida: u64, subida: u64, config: Config }
pub struct Detalhe { arquivos: Vec<ArquivoDetalhe>, pedacos: Vec<u8>, total_pedacos: u32, tamanho_pedaco: u32, trackers: u32, magnet: String }
pub struct Config { pasta_padrao, max_baixando: u32, limite_descida: Option<u32>, limite_subida: Option<u32>,
                    alvo_ratio: Option<f32>, rede: Rede, tema: Tema, reduzir_movimento: bool }
pub struct Rede { escuta: IpAddr, porta: u16, dht: bool, lsd: bool, upnp: bool }   // Rede::so_local(porta) para teste e demo

impl Motor {
    async fn abrir(pasta_estado: &Path, rede: Option<Rede>) -> Result<Motor, Erro>;   // pega a trava, restaura e liga o laço
    async fn previa(&self, fonte: Fonte) -> Result<Previa, Erro>;      // não escreve nada na pasta de destino
    async fn adicionar(&self, id: Id, adicao: Adicao) -> Result<(), Erro>;
    async fn pausar(&self, id: Id); async fn retomar(&self, id: Id);
    async fn remover(&self, id: Id, apagar_arquivos: bool);
    async fn escolher_arquivos(&self, id: Id, arquivos: Vec<usize>);
    async fn verificar(&self, id: Id); async fn mover_na_fila(&self, id: Id, para: u32);
    async fn configurar(&self, config: Config);
    fn retrato(&self) -> Arc<Retrato>; fn assinar(&self) -> watch::Receiver<Arc<Retrato>>;
    async fn detalhe(&self, id: Id) -> Result<Detalhe, Erro>;
    async fn fechar(self);
}
```

A tela tem uma entrada só, que o `app` chama a cada quadro e que os testes chamam com dados montados à mão:

```rust
pub struct Entrada<'a> { retrato: &'a Retrato, detalhe: Option<&'a Detalhe>, previa: Option<&'a Result<Previa, Erro>>, avisos: &'a [String] }
pub enum Pedido { Previa(Fonte), Adicionar(Id, Adicao), Pausar(Id), Retomar(Id), Remover(Id, bool), EscolherArquivos(Id, Vec<usize>),
                  Verificar(Id), MoverNaFila(Id, u32), Configurar(Config), Detalhar(Option<Id>), EscolherPasta, EscolherTorrents, AbrirPasta(PathBuf) }
impl Tela { pub fn desenhar(&mut self, ui: &mut egui::Ui, entrada: &Entrada) -> Vec<Pedido>; }
```

`Tela` guarda só o que é da interface: seleção, ordenação, filtro e diálogo aberto. Diálogo do sistema (`rfd`) e abrir pasta são pedidos que o `app` atende: a `tela` não toca disco.

## Fluxo de dados

**Adicionar.** `previa(fonte)`: arquivo é lido com teto de 32 MiB; magnet entra no retrato como "buscando metadados" e a busca roda numa tarefa cancelável. A librqbit devolve a lista (`list_only`), `nucleo::caminho` valida cada nome, e a prévia volta com os bytes do torrent guardados pelo `Id`. `adicionar(id, adicao)` confere a pasta, grava a intenção no estado próprio e só então chama a librqbit, sempre parado; quem inicia é a fila.

**Laço de controle (500 ms).** Lê os fatos de cada torrent (estado do motor, bytes, velocidade, concluído), soma o enviado ao acumulado, chama `nucleo::fila::decidir(fatos, regras)`, aplica as ações com `pause`/`unpause`, monta o `Retrato` e publica num `tokio::sync::watch`. O estado próprio é gravado quando a intenção muda e a cada 30 s.

**Estado mostrado** (`nucleo::estado`, função pura):

| Fato do motor | Intenção | Estado |
|---|---|---|
| ainda sem metadados | qualquer | buscando metadados |
| `Initializing` | qualquer | verificando |
| `Live`, não concluído | rodar | baixando |
| `Live`, concluído | rodar | semeando |
| `Paused`, não concluído | pausado pela fila | na fila |
| `Paused`, não concluído | pausado pela pessoa | parado |
| `Paused`, concluído | qualquer | concluído |
| `Error` | qualquer | com erro (com a mensagem) |

**Fila** (`nucleo::fila`, função pura). Candidatos são os incompletos que a pessoa não pausou e que não estão com erro, na ordem. Os primeiros `max_baixando` rodam; o resto fica pausado pela fila. Concluído com `alvo_ratio` atingido (`enviado / tamanho total`) é pausado pela meta. Sem alvo, semeia até a pessoa parar.

**Janela.** O `app` sobe o `Motor` numa thread com runtime tokio. A tela guarda o `watch::Receiver`; a cada retrato novo a ponte chama `request_repaint()`. Sem retrato novo e sem entrada, a janela não redesenha. Ações da tela viram pedidos num canal; erros voltam como aviso na barra inferior. O `Detalhe` é pedido só para o torrent selecionado, a cada segundo.

**CLI.** Abre o `Motor` no próprio processo.

| Comando | O que faz |
|---|---|
| `correnteza arquivos <fonte>` | lista nome, tamanho e índice dos arquivos |
| `correnteza baixar <fonte>... [--pasta P] [--so 0,2] [--parado] [--ate-ratio R] [--sair-ao-concluir]` | adiciona e roda mostrando o progresso |
| `correnteza rodar` | roda a sessão guardada até Ctrl-C |
| `correnteza lista` | mostra o último retrato gravado, sem abrir o motor |
| `correnteza pausar\|retomar\|verificar <id>`, `remover <id> [--apagar-arquivos]`, `fila <id> <posição>` | muda e grava |
| `correnteza limite [--descida N] [--subida N]`, `criar <caminho> --tracker URL -o arquivo.torrent` | ajustes e criação |

Globais: `--estado <pasta>`, `--so-local <porta>`, `--json`. `<id>` aceita prefixo único do hash. Saída: 0 certo, 1 erro, 2 uso, 3 estado em uso por outro processo.

## Decisões

| Decisão | Alternativas | Escolha e motivo |
|---|---|---|
| Motor | Motor próprio; `cratetorrent` (parado); `libtorrent` em C++ por FFI (quebra o "tudo em Rust") | **`librqbit` 9.1.0**, Apache-2.0. O protótipo passou em tudo que a v1 precisa: `.torrent`, magnet, listar, escolher e trocar arquivos, pausar, limite global ao vivo, estado, bytes, velocidade, tempo, mapa de pedaços e retomada depois de `abort()`. Compilada sem as features padrão, com `rust-tls`: sem API HTTP, sem interface web, sem OpenSSL |
| O que fica por nossa conta | Pedir no upstream e esperar | **Fila, meta de ratio, ratio acumulado, "na fila", "buscando metadados" e validação extra de caminho**, tudo como função pura sobre `pause`/`unpause`. São cerca de 300 linhas de domínio, não um motor |
| Limite por torrent | Recriar o torrent para trocar o limite | **Fora da v1.** A librqbit só aceita na hora de adicionar |
| Verificar de novo | API privada | **Esquecer e adicionar de novo** sobre os mesmos arquivos, com o `.torrent` guardado: a conferência inicial refaz os hashes |
| Interface | `iced` 0.14 (sem AccessKit no upstream; última versão de 12/2025); `slint` 1.19 (GPL-3.0 ou licença própria, atrito com Apache-2.0); `gpui` 0.3 (acessibilidade recente, API instável); webview | **`egui`/`eframe` 0.38.1.** Medido: 10.000 linhas a 0,13 ms por quadro, linha com papel, nome e foco na árvore do AccessKit, teclado, tema próprio e imagem sem janela. É a mesma do `puxa` (`../puxa/docs/arquitetura.md`). Webview descartado: não foi preciso |
| Lista | `TableBuilder` do `egui_extras` | **Lista própria** sobre `ScrollArea::show_rows`: a `TableBuilder` não cria nó de linha para o leitor de tela e não deixa desenhar o mapa de pedaços na linha. Sem `egui_extras` |
| Domínio em crate | Módulo dentro do motor, com teste que proíbe imports | **Crate `nucleo`**: o compilador garante a pureza e a tela depende dele sem compilar a librqbit |
| Tela em crate | Tudo no `app` | **Crate `tela`**: teste de tela compila em 1 min em vez de 5 e não quebra quando o motor está em obra |
| Persistência | Só a da librqbit; SQLite; só a nossa (sem fastresume: reconferir tudo ao abrir) | **As duas, com papéis separados.** A librqbit guarda o que é dela (`session.json`, `.torrent`, mapa de pedaços) e dá a retomada rápida. `correnteza.json` guarda a intenção: ordem, pausado por quem, pasta, arquivos, enviado acumulado, datas, magnets pendentes e config. Teto: regravar o JSON inteiro fica caro perto de 50 mil torrents; aí migra para SQLite |
| Reconciliar ao abrir | Confiar em um lado só | Torrent que está no nosso e sumiu do motor é adicionado de novo pelo `.torrent` guardado; torrent que está no motor e não no nosso é adotado, parado. Nada é apagado |
| Instância única | Arquivo com PID | **`File::try_lock` da biblioteca padrão** num arquivo da pasta de estado: o sistema solta a trava se o processo morrer |
| CLI com o app aberto | API local, socket | **Recusa com código 3.** Controlar o app aberto fica fora da v1. `lista` lê o último retrato gravado |
| Identificador | Número da sessão da librqbit | **Info hash**: não muda ao reabrir |
| `.torrent` por URL | Aceitar `http(s)` | **Não na v1**: a librqbit lê a resposta sem teto |
| Rede padrão | Tudo ligado | DHT e LSD ligados, **UPnP desligado** (mexe no roteador; a pessoa liga em Ajustes), porta sorteada no primeiro uso e guardada. Trocar a rede vale ao reabrir; limites valem na hora |
| Diálogo de arquivo | Navegador de pastas próprio | **`rfd` 0.18.0** (diálogo do sistema), mais um campo de texto, que atende teclado e teste |
| Ícones | SVG com `resvg`; crate `egui-phosphor` | **Fonte Phosphor 2.1.2 (MIT) embutida**, com os códigos usados numa lista só. Igual ao `puxa` |
| Senhas | `keyring` já na v1 | **Nenhum segredo na v1** (sem proxy com senha). Entrou proxy, a senha vai para o chaveiro |
| Captura de tela | `screencapture` (pede permissão e pode pegar a tela do dono) | **A janela fotografa a si mesma** (`ViewportCommand::Screenshot`): `--print arquivo.png` e `--filme pasta` |

Dependências diretas, todas declaradas pela T1 em `[workspace.dependencies]`: `librqbit =9.1.0` (sem features padrão, `rust-tls`), `tokio =1.55.0`, `serde =1.0.230`, `serde_json =1.0.157`, `thiserror =2.0.22`, `tracing =0.1.45`, `tracing-subscriber =0.3.24`, `directories =6.0.0`, `clap =4.6.10`, `eframe =0.38.1` (`accesskit`, `wgpu`, `wayland`, `x11`; sem `default_fonts`), `egui =0.38.1`, `rfd =0.18.0`; só em teste: `egui_kittest =0.38.1` (`wgpu`, `snapshot`), `image =0.25`, `sha2 =0.11.3`, `tempfile =3.27.0`.

## Segurança

- **Caminho.** Cada nome vindo do torrent (pasta raiz e arquivos) passa por `nucleo::caminho` antes de qualquer escrita. Recusa: componente vazio, `.`, `..`, separador ou `:` dentro do componente, caminho absoluto, caractere de controle, nome reservado do Windows (`CON`, `NUL`, `COM1`...), ponto ou espaço no fim, componente acima de 255 bytes. Depois de juntar com a pasta escolhida, confere que o resultado começa nela e que nenhum trecho já existente é link simbólico para fora. A librqbit recusa `..` e separador por conta própria; o resto é nosso.
- **Leitura limitada.** `.torrent` em disco: 32 MiB, conferido pelo tamanho antes de ler. Metadados de magnet: 32 MiB, da librqbit. Sem `.torrent` por URL. Resposta de tracker HTTP não tem teto no motor: a T6 mede com tracker hostil; se a memória crescer sem limite, entra em "limites conhecidos" e em `docs/primeiras-tarefas.md` como correção a propor no upstream.
- **Superfície.** Nenhuma porta de controle: a API HTTP da librqbit não é compilada. A única porta aberta é a do protocolo.
- **Segredos.** A v1 não guarda senha. URL de tracker pode trazer chave pessoal: nunca vai para log nem para a lista (a tela mostra só o host). Pasta de estado com permissão 0700 no Unix.
- **Apagar.** "Remover apagando" só apaga os arquivos listados no torrent, dentro da pasta dele; a confirmação mostra a pasta e vem desmarcada.
- **Testes.** `Rede::so_local`: escuta em `127.0.0.1`, porta anunciada explícita, DHT, LSD e UPnP desligados. Um teste falha se a suíte montar outra rede.
- **Cadeia de dependências.** `Cargo.lock` no repositório, `--locked` em tudo, `cargo-deny` no CI para licença e alertas, `licencas-terceiros.md` gerado do `cargo metadata`.
- **Privacidade do tráfego.** Sem criptografia de protocolo (MSE): fica nos limites conhecidos do README.
- **GPL.** Nada do código do qBittorrent. O estudo em `../programa/estudos/qbittorrent.md` só usa textos e chaves visíveis.

## Falhas

| Falha | Comportamento |
|---|---|
| Processo morto no meio | Ao abrir, a librqbit retoma pelo mapa de pedaços gravado; pedaço incompleto é baixado de novo. Provado no protótipo |
| `correnteza.json` ilegível | Carrega o `.bak`; se falhar, guarda como `.corrompido`, adota os torrents do motor parados e avisa. Nunca apaga |
| `session.json` do motor ilegível | Readiciona pelo `.torrent` guardado e pela nossa intenção; os arquivos são conferidos de novo |
| Disco cheio, pasta sem permissão ou sumida | Torrent vai para "com erro" com a mensagem; "Retomar" tenta de novo. Os outros seguem |
| Magnet sem pares | Fica "buscando metadados" até a pessoa cancelar; sobrevive a reabrir |
| Porta ocupada | Sorteia outra, guarda e avisa na barra inferior |
| Tracker fora do ar | O torrent segue com os outros meios; a contagem de pares mostra zero |
| Segunda instância | App mostra "o Correnteza já está aberto" e sai; CLI sai com código 3 |
| Fechar a janela | `fechar()` para a sessão e grava o estado, com prazo de 5 s |
| Pasta escolhida some entre a prévia e o início | Erro na hora de adicionar, nada é gravado |

Não coberto na v1: mover dados, aviso de espaço livre antes de começar e reparo automático de arquivo alterado por fora (a pessoa usa "Verificar de novo").

## Direção visual

Turquesa sobre grafite frio, com tema claro neutro. A ideia que só serve a este projeto: **o torrent é um canal de pedaços, e o que chegou aparece como água enchendo o canal.** O progresso de cada linha não é uma barra lisa: é o mapa de pedaços daquele torrent reduzido a 48 células, então dá para ver o que falta e onde. O mesmo desenho, grande, é a peça central do painel de detalhe e a primeira dobra do site.

Movimento com função: a célula acende quando o pedaço chega (mudança de estado) e, ao concluir, uma passada única percorre o canal da esquerda para a direita (o torrent passou a semear). Nada em laço. Com "Reduzir movimento" em Ajustes, as mudanças aparecem sem transição (o egui não lê a preferência do sistema; o site usa `prefers-reduced-motion`).

Composição da janela: barra de ações no topo (adicionar arquivo, colar magnet, retomar, pausar, remover, filtro por nome); lateral com os estados e a contagem de cada um; lista densa no centro (linha de 28 px, cabeçalho que ordena); painel de detalhe embaixo com o canal grande, os arquivos com caixa de marcar e os dados gerais; barra inferior com descida e subida totais, limites, porta e avisos. Cantos de 4 px, borda de 1 px, sem sombra e sem gradiente.

### Tokens

Contraste calculado em 23/12/2026, entre parênteses, sempre contra `superficie-2`, que é o pior caso nos dois temas.

| Token | Escuro (padrão) | Claro |
|---|---|---|
| `fundo` | `#0F1317` | `#F6F7F8` |
| `superficie` | `#161B21` | `#FFFFFF` |
| `superficie-2` (seleção, cabeçalho) | `#1D242B` | `#E6EBEE` |
| `borda` (divisória, sem informação) | `#2A333C` | `#D5DADF` |
| `borda-controle` (campo, caixa de marcar, contorno do canal) | `#6E7E8A` (3,7) | `#6B7781` (3,8) |
| `texto` | `#E6EDF0` (13,2) | `#14181C` (14,9) |
| `texto-2` | `#9AA7B0` (6,4) | `#55616B` (5,3) |
| `turquesa` (célula cheia e botão principal) | `#2DD4BF`, com texto `#06211E` (9,1) | `#0F766E`, com texto `#FFFFFF` (5,5) |
| `turquesa-texto` (link, foco, número em destaque) | `#2DD4BF` (8,4) | `#0D6B64` (5,3) |
| `canal` (célula vazia; cheia contra vazia passa de 3:1) | `#2A333C` | `#D5DADF` |
| `semeando` | `#7DD3FC` (9,4) | `#075985` (6,3) |
| `verificando` | `#F2C14E` (9,3) | `#7A4D00` (6,1) |
| `erro` | `#FF8A80` (6,9) | `#B42318` (5,5) |

Os valores finais e o contraste são de quem implementa: um teste calcula a razão de cada par texto e fundo e falha abaixo de 4,5:1 (3:1 para borda de controle e anel de foco).

- **Título:** Bricolage Grotesque 600 e 800 (OFL-1.1), no nome do torrent do painel de detalhe, nos títulos de diálogo, na tela vazia e no site.
- **Texto:** Instrument Sans 400 e 600 (OFL-1.1). **Números, hash e tamanhos:** JetBrains Mono 400 e 500 (OFL-1.1), para as colunas não dançarem.
- O egui lê TTF e OTF, não WOFF2, e sem `default_fonts` não tem fonte nenhuma: o app registra as três antes do primeiro quadro, embutidas dos repositórios dos autores, com tag, SHA-256 e licença em `assets/fontes/`. O site usa os WOFF2 das mesmas famílias em `site/fontes/`, com a licença junto.
- Tamanhos no app: 12 legenda, 13 corpo e lista, 15 ênfase, 22 título. Espaços: 4, 8, 12, 16, 24.
- Ícones: Phosphor, um conjunto só. Botão só com ícone tem nome acessível.
- Estado nunca depende só de cor: ícone e texto acompanham.

### Telas e estados

- **Lista:** vazia (instrução de abrir um `.torrent` ou colar um magnet, com os dois botões), com dados, com 10.000 itens, com nome longo (cortado no meio, completo na dica e no leitor de tela), filtrada sem resultado.
- **Detalhe:** buscando metadados (com "Cancelar"), verificando, baixando, semeando, parado, na fila (com a posição), concluído (com "Abrir pasta"), com erro (motivo e "Tentar de novo").
- **Adicionar:** prévia com nome, tamanho, pasta (campo e botão), árvore de arquivos com caixas e soma do escolhido, "adicionar parado", "no topo da fila"; erro de torrent recusado com o motivo; vários `.torrent` de uma vez.
- **Remover:** confirmação com a pasta e a caixa "apagar também os arquivos", desmarcada.
- **Ajustes:** pasta padrão, fila, limites, meta de ratio, rede (porta, DHT, LSD, UPnP, com "vale ao reabrir"), tema, reduzir movimento.

Teclado: setas, Home, End e PageUp/PageDown andam na lista; Shift estende a seleção; Cmd/Ctrl+A seleciona tudo; Cmd/Ctrl+O abre `.torrent`; Cmd/Ctrl+V na lista cola magnet; Espaço pausa e retoma; Delete remove; Cmd/Ctrl+F filtra; Cmd/Ctrl+vírgula abre Ajustes; Esc fecha diálogo; Tab percorre tudo.

Leitor de tela: cada linha é um nó `Role::Row` com nome composto ("nome, estado, 42%, 1,2 MiB/s, restam 3 min") e seleção marcada com `set_selected` (o `WidgetInfo::selected` do egui vira `toggled`). O canal é um `ProgressIndicator` com nome "128 de 160 pedaços".

## Como a tela é provada

- `egui_kittest` roda a interface real sem janela: acha controles pelo nome acessível, reprova controle sem nome, simula teclado e gera imagem. Os testes de árvore e de teclado rodam nos três sistemas; a comparação de imagem só no macOS.
- `correnteza-app --print arquivo.png` e `--filme pasta`: a janela real fotografa a si mesma, sem permissão de gravação de tela e sem capturar a tela do dono. `--fumaca` abre, desenha 60 quadros e sai com código 0. Sempre sob `python3 ../programa/bin/vez tela 1`.
- Leitor de tela de verdade (VoiceOver, NVDA) depende do dono: ligar o VoiceOver muda ajuste do macOS.
- Windows e Linux: o CI compila, testa e guarda os binários. A janela nesses sistemas fica "não testada" até alguém abrir.

## Não medido no planejamento

Janela real do `eframe` neste Mac, VoiceOver falando, comportamento com disco cheio, tracker hostil, dezenas de torrents ao mesmo tempo, compilação no Windows e no Linux. Cada item tem tarefa no plano (T1, T2, T6, T7 e T8).
