# Seedpace: arquitetura

Stack: Rust 1.97.1 (edição 2024), motor `librqbit` 9.1.0 (Apache-2.0) sobre `tokio` 1.55.0, com cópia local corrigida de `librqbit-tracker-comms` 9.1.0 (Apache-2.0) em `third_party/`; interface em `egui`/`eframe` 0.38.1 (MIT ou Apache-2.0), testes de tela com `egui_kittest` 0.38.1. Versões conferidas no crates.io em 23/12/2026 e travadas com `=` no `Cargo.toml` da raiz. Licença do projeto: Apache-2.0.

As duas escolhas caras (motor e biblioteca de interface) foram medidas antes do plano. Fontes, comandos e saídas em `docs/prototipos/README.md`.

## Módulos

```
crates/core     seedpace-core       domínio puro: sem rede, disco, relógio, tokio nem librqbit
  contract      tipos que cruzam as bordas: Source, Preview, AddOptions, Summary, Snapshot, Details, Config, Error
  state         Facts do motor + Intent da pessoa -> State (os 8)
  queue         Facts + Rules -> Actions (iniciar, pausar pela fila, pausar pela meta de ratio); soma do enviado por diferenças
  path          valida cada nome do torrent com as regras do sistema (recebidas por parâmetro), monta o destino final e acha conflito entre torrents e dentro do mesmo torrent
  format        bytes, velocidade, tempo restante, ratio; leitura de "2M", "500K"
crates/engine   seedpace-engine     borda: librqbit, disco e relógio
  rqbit         único arquivo de src que importa a librqbit: sessão, adicionar, listar, fatos, mapa de pedaços
  store         estado próprio em JSON com gravação atômica e .bak, cópia de cada .torrent, marca de sessão aberta e trava de instância
  destination   confere o destino antes de escrever, apaga só o que é do torrent e faz o sync dos arquivos
  control       o item da lista em memória: leitura do motor, enviado acumulado, resumo e detalhe
  engine        API pública (struct Engine), a mesma para o CLI e para a janela, e o laço de 500 ms: lê fatos, chama core::queue, aplica, publica o Snapshot
  tests/support tracker HTTP de teste, gerador de arquivos, portas 4250 a 4259
  examples/demo semeador e tracker locais com conteúdo de exemplo, para o README, os prints e o vídeo
crates/cli      seedpace-cli        binário `seedpace`
crates/ui       seedpace-ui         biblioteca egui: tema, fontes, componentes e telas. Depende só do core
  list, details, dialogs, tree, components, piece_bar, theme, icons, paths
crates/app      seedpace-app        binário da janela
  main          opções: --state, --local-only, --smoke, --print, --script, --record
  window        eframe: chama a tela a cada quadro e entrega os pedidos à ponte
  bridge        ponte com o motor
  automation    opera, fotografa e grava a própria janela por um roteiro
assets/         fonts/ e icons/, com as licenças
third_party/librqbit-tracker-comms   cópia da 9.1.0 com teto e prazo na resposta do tracker HTTP e o modo só loopback, ligada por [patch.crates-io]
scripts/        smoke.sh, evidence.sh e licenses.py
site/           página estática, sem build
qa/             teste da página no Playwright, em Chromium, Firefox e WebKit
```

Dependência aponta para dentro: `app` conhece `ui` e `engine`; `cli` conhece `engine`; `ui` e `engine` conhecem `core`; `core` não conhece ninguém. O `Cargo.toml` do `core` só tem `serde` e `icu_normalizer` (tabela Unicode, sem E/S): a pureza é garantida pelo compilador, não por convenção.

Não há trait `Engine`. A tela é função do `Snapshot` (dado puro) e devolve pedidos (enum puro); por isso é testada com retratos montados à mão, sem implementação falsa de nada.

### Contrato

```rust
pub enum Source { File(PathBuf), Magnet(String), Pending(Id) }   // Pending: magnet que já está na lista
pub struct Preview { id: Id, name: String, total: u64,
                     root: Option<String>,           // subpasta do torrent de vários arquivos; None quando é um arquivo só
                     files: Vec<PreviewFile> }       // índice, caminho relativo e tamanho
pub struct AddOptions { dir: PathBuf, files: Option<Vec<usize>>, stopped: bool, at_top: bool,
                        use_existing: bool }         // a pessoa confirmou que os arquivos que já estão no destino são deste torrent
pub enum State { FetchingMetadata, Verifying, Downloading, Seeding, Queued, Stopped, Completed, Failed }
pub struct Summary {
    id: Id,                     // info hash em hexadecimal: estável entre sessões
    name: String,
    dir: PathBuf,               // destino final, já com a subpasta do torrent
    state: State, error: Option<String>,
    awaiting_choice: bool,      // magnet resolvido sem pasta nem arquivos escolhidos
    size: u64,                  // só dos arquivos escolhidos
    downloaded: u64, uploaded: u64,   // uploaded é o acumulado: não zera ao pausar nem ao reabrir
    down_rate: u64, up_rate: u64,     // bytes por segundo
    eta: Option<Duration>, peers: u32, position: u32,
    piece_bar: Vec<u8>,         // mapa de pedaços reduzido a 48 células: quanto de cada uma já chegou, de 0 a 255
    added_at: u64, completed_at: Option<u64>,        // segundos Unix
}
pub struct Snapshot { serial: u64, torrents: Vec<Summary>, down_rate: u64, up_rate: u64, config: Config }
pub struct Details { files: Vec<FileDetails>, pieces: Vec<u8>, piece_count: u32, piece_size: u32, trackers: u32, magnet: String }
pub struct FileDetails { index: usize, path: PathBuf, size: u64, downloaded: u64, selected: bool, preexisting: bool }
pub struct Config { default_dir: PathBuf, max_downloading: u32, down_limit: Option<u32>, up_limit: Option<u32>,
                    ratio_target: Option<f32>, network: Network, theme: Theme, reduce_motion: bool }
pub struct Network { listen: IpAddr, port: u16, dht: bool, lsd: bool, upnp: bool }   // Network::local_only(port) para teste e demo
pub enum Error {
    NotFound(Id), StateInUse, InvalidTorrent(String),
    PathRejected { name: String, reason: String },
    DestinationOccupied { existing: Vec<PathBuf> },   // só segue com AddOptions.use_existing
    FileLarger { path: PathBuf },                     // o arquivo no disco é maior que o do torrent: nunca segue
    DestinationOwned { path: PathBuf, owner: Id },    // o caminho é de outro torrent da lista: nunca segue
    NotDeleted { remaining: Vec<(PathBuf, String)> }, // caminho e motivo de cada arquivo que ficou
    Disk(String), Engine(String),
}

impl Engine {
    async fn open(state_dir: &Path, network: Option<Network>) -> Result<Engine, Error>;   // pega a trava, restaura e liga o laço
    async fn preview(&self, source: Source) -> Result<Preview, Error>;   // não escreve nada na pasta de destino
    async fn add(&self, id: Id, add_options: AddOptions) -> Result<(), Error>;
    async fn add_magnet(&self, magnet: String, add_options: AddOptions) -> Result<Id, Error>;   // volta na hora; o pedido vale quando os metadados chegam
    async fn pause(&self, id: Id) -> Result<(), Error>;
    async fn resume(&self, id: Id) -> Result<(), Error>;                 // também é o "Tentar de novo" de quem está com erro
    async fn remove(&self, id: Id, delete_files: bool) -> Result<(), Error>;
    async fn select_files(&self, id: Id, files: Vec<usize>) -> Result<(), Error>;
    async fn verify(&self, id: Id) -> Result<(), Error>;
    async fn move_in_queue(&self, id: Id, to: u32) -> Result<(), Error>;
    async fn configure(&self, config: Config) -> Result<(), Error>;
    fn snapshot(&self) -> Arc<Snapshot>; fn subscribe(&self) -> watch::Receiver<Arc<Snapshot>>;
    async fn details(&self, id: Id) -> Result<Details, Error>;
    async fn close(self) -> Result<(), Error>;
}

// Sem abrir o motor.
fn preview_file(path: &Path) -> Result<Preview, Error>;
fn last_snapshot(dir: &Path) -> Result<Option<Snapshot>, Error>;   // lê snapshot.json
fn magnet_id(magnet: &str) -> Result<Id, Error>;
```

Toda ação devolve `Result`. A janela mostra o erro na barra inferior e o CLI sai com 1: `pause` de um id que não existe é `NotFound`, e "remover apagando" que não conseguiu apagar devolve `NotDeleted` com a lista.

A tela tem uma entrada só, que o `app` chama a cada quadro e que os testes chamam com dados montados à mão:

```rust
pub struct FrameData<'a> { snapshot: &'a Snapshot, details: Option<&'a (Id, Details)>, preview: Option<&'a Result<Preview, Error>>,
                           reply: Option<&'a Result<(), Error>>,     // resposta do último Add ou Configure: o diálogo mostra o aviso e, se couber, a confirmação
                           preexisting: Option<&'a Preexisting>,     // o que "remover apagando" apaga e o que deixa
                           notices: &'a [String] }
pub enum Request { Preview(Source), Abandon(Source), Add(Id, AddOptions), Pause(Id), Resume(Id), Remove(Id, bool), CheckRemoval(Vec<Id>),
                   ClearNotices, SelectFiles(Id, Vec<usize>), Verify(Id), MoveInQueue(Id, u32), Configure(Config), ShowDetails(Option<Id>),
                   PickFolder, PickTorrents, OpenFolder(PathBuf) }
impl Screen { pub fn draw(&mut self, ui: &mut Ui, data: &FrameData) -> Vec<Request>; }
```

`Screen` guarda só o que é da interface: seleção, ordenação, filtro e diálogo aberto. Diálogo do sistema (`rfd`) e abrir pasta são pedidos que o `app` atende: a `ui` não toca disco.

## Fluxo de dados

**Prévia.** `preview(Source::File)`: o arquivo é lido com teto de 32 MiB, a librqbit devolve a lista (`list_only`), `core::path` valida o nome do torrent e o de cada arquivo, e a prévia volta com os bytes do torrent guardados em memória pelo `Id`. A pasta final que a tela mostra sai de `core::path::destination(dir, preview)`.

**Adicionar.** Torrent que já está na lista só devolve `Ok` se a pasta final e os arquivos escolhidos forem os mesmos; se não, erro, e o item não muda. Para torrent novo, `add(id, add_options)` segue esta ordem:

1. **Destino montado por nós.** Torrent de vários arquivos vai sempre para `<pasta>/<nome do torrent>`; torrent de um arquivo só vai para `<pasta>`. A librqbit recebe esse caminho pronto em `output_folder`, porque com `output_folder` ela não cria a subpasta e solta os arquivos na pasta escolhida (`session.rs:1299-1304`). Nome de torrent vazio vira o info hash.
2. **Destino conferido antes de escrever.** Vale para todos os arquivos do torrent, não só os escolhidos: a librqbit abre todos e grava no vizinho o pedaço da divisa.
   - O caminho é igual ao de um arquivo de outro torrent da lista (comparação sem diferenciar maiúsculas): `DestinationOwned`, sempre. Se o outro perdeu a cópia do `.torrent` e não dá para saber os arquivos dele, a subpasta inteira dele conta como ocupada. Ao abrir, os nomes de todos são lidos antes de o primeiro voltar.
   - Já existe arquivo maior que o do torrent: `FileLarger`, sempre. A librqbit o cortaria com `set_len` (`initializing.rs:275`; medido: `leia-me.txt` de 3 MiB cortado para 1 MiB).
   - Já existe arquivo com esse nome: `DestinationOccupied` com a lista, a não ser que a `AddOptions` traga `use_existing`. Na janela, o diálogo mostra a lista e a caixa "usar os arquivos que já estão aqui", desmarcada; no CLI, `--use-existing`.
   - A pasta escolhida não existe ou não é pasta: erro. Em todos esses casos nada é gravado.
3. **Registro antes do motor.** Grava a cópia do `.torrent` em `torrents/<hash>.torrent` e, em `seedpace.json`, a intenção, o destino, os arquivos escolhidos e `preexisting` (os arquivos que já estavam no destino).
4. **Só então a librqbit**, sempre parado e com `overwrite: true`; quem inicia é a fila. `overwrite: true` é obrigatório para semear o que já existe e para "Verificar de novo" (com `false` a adição falha com "File exists"); quem protege o arquivo da pessoa é o passo 2. Se a librqbit falhar aqui (disco cheio, sem permissão), o erro volta e o item fica na lista como "com erro"; `resume`, ou o mesmo pedido de novo, tenta outra vez. Enquanto a librqbit não aceitou o torrent, arquivo com conteúdo que apareceu depois é da pessoa: a nova tentativa volta `DestinationOccupied`, "remover apagando" o poupa, e só o mesmo pedido com `use_existing` confirma. Arquivo vazio não conta, porque a tentativa que falha no meio deixa alguns.

**Magnet.** `preview(Source::Magnet)` registra o magnet em `seedpace.json`, sem `AddOptions`; o item entra no retrato como "buscando metadados" e a busca roda numa tarefa do motor, que não depende de quem pediu: fechar o diálogo não cancela, `remove` cancela, e ao reabrir a busca recomeça. A cada 2 minutos sem resposta ela também recomeça, porque a librqbit tenta cada par uma vez só por busca. O `so=` do magnet é descartado: quem escolhe é a pessoa, e uma faixa gigante esgotaria a memória. `add_magnet(magnet, add_options)` faz o mesmo e guarda a `AddOptions` junto; é o que `seedpace download` usa. Quando os metadados chegam, os nomes são validados e o `.torrent` é gravado em `torrents/`. Daí:

- Há `AddOptions` guardada: segue os passos de Adicionar. Se a conferência de destino recusar, o item fica "com erro" com o motivo e também com `awaiting_choice`: `add` aceita outra pasta.
- O diálogo está aberto: a `preview` que esperava devolve a lista e a pessoa escolhe ali.
- Nenhum dos dois (a pessoa fechou o app antes dos metadados): o item fica "parado" com `awaiting_choice`. A tela oferece "Escolher pasta e arquivos", que pede `preview(Source::Pending(id))`, respondida na hora pela cópia guardada, e termina em `add`.

**Laço de controle (500 ms).** Lê os fatos de cada torrent (estado do motor, bytes, velocidade, concluído), soma o enviado ao acumulado, chama `core::queue::decide(facts, rules)`, aplica as ações com `pause`/`unpause`, monta o `Snapshot` e publica num `tokio::sync::watch`. O estado próprio é gravado quando a intenção muda e a cada 30 s.

**Enviado acumulado.** O `uploaded_bytes` da librqbit vale só enquanto o torrent está `Live`: fora disso `stats()` devolve 0, e o contador recomeça a cada retomada (`torrent_state/mod.rs:517` e `544`; medido: 42.991.616 ativo, 0 depois de pausar, 0 depois de retomar). Como a fila e a meta funcionam pausando e retomando, o acumulado é soma de diferenças, em `core::queue::accumulate(accumulated, last, current)`: a cada leitura `Live` soma `current - last`, ou `current` se for menor que `last`; leitura fora de `Live` não soma e zera o `last`. O motor lê o contador imediatamente antes de cada `pause`, de cada `delete` e do `close`, e grava o acumulado junto com a mudança de intenção. O acumulado nunca diminui.

**Estado mostrado** (`core::state`, função pura e total). Intenções: rodar, semear sem meta, pausado pela pessoa, pausado pela fila, pausado pela meta.

| Fato do motor | Intenção | Estado |
|---|---|---|
| magnet sem metadados | qualquer | buscando metadados |
| magnet resolvido, sem `AddOptions` | qualquer | parado, com `awaiting_choice` |
| fora do motor: a adição ou a readição falhou | qualquer | com erro (com a mensagem) |
| `Initializing`, conferência rodando | qualquer | verificando |
| `Initializing`, conferência interrompida | pausado pela pessoa | parado |
| `Initializing`, conferência interrompida | pausado pela fila ou pela meta | na fila |
| `Live`, não concluído | qualquer | baixando |
| `Live`, concluído | qualquer | semeando |
| `Paused`, não concluído | pausado pela fila ou pela meta | na fila |
| `Paused`, não concluído | pausado pela pessoa | parado |
| `Paused`, concluído | qualquer | concluído |
| `Error` | qualquer | com erro (com a mensagem) |

A librqbit devolve `Initializing { paused: true }` em dois casos diferentes: o torrent adicionado parado, que está conferindo de verdade, e o torrent pausado no meio da conferência, que parou de conferir e fica assim até ser retomado (`torrent_state/mod.rs`, `start` e `pause`). O sinal dela não separa os dois. Quem separa é o `engine`: "conferência interrompida" é o fato "eu chamei `pause` enquanto estava `Initializing`", guardado em memória e limpo ao retomar. Retomar quem foi interrompido é esquecer e adicionar de novo: na librqbit, retomar enquanto a conferência antiga ainda está parando perde o pedido. Ao reabrir, a conferência recomeça, então a marca nasce limpa.

**Fila** (`core::queue`, função pura). Candidatos são os incompletos que a pessoa não pausou, que não estão com erro e que não aguardam escolha, na ordem. Os primeiros `max_downloading` rodam; o resto fica pausado pela fila. Concluído que a pessoa não pausou semeia sem ocupar vaga. Concluído com `ratio_target` atingido (`enviado acumulado / tamanho total`) é pausado pela meta e continua assim nos ciclos seguintes, porque o acumulado não zera. Sem alvo, semeia até a pessoa parar. Três regras fecham as bordas:

- `select_files` que deixa o torrent incompleto limpa "pausado pela meta": ele volta a ser candidato.
- `resume` num concluído pela meta vira "semear sem meta" e semeia até a pessoa pausar. Sem isso o botão não faria nada.
- Subir ou tirar o alvo devolve à semeadura quem estava pausado pela meta e ficou abaixo do novo alvo.

`resume` não passa por cima da fila: sem vaga, o torrent vai para "na fila" sem começar a baixar. Quem concluiu enquanto esperava começa a semear no ciclo seguinte.

**Ajustes.** `configure` recusa valor que não serve (máximo 0, limite abaixo de 16 KiB/s, meta que não é maior que zero, pasta padrão nova que não existe) e grava antes de aplicar: se o disco falhar, nada muda. Máximo, meta e limites valem na hora; a rede vale ao reabrir. A rede passada em `open` (`--local-only`) vale só naquela sessão e não vai para o disco quando a pessoa muda outro ajuste.

**Mapa de pedaços.** `Summary.piece_bar` tem 48 células e `Details.pieces` tem uma por pedaço, até 480. Cada célula só vale 255 com tudo o que ela cobre no disco e só vale 0 sem nada. O mapa é do torrent inteiro: com arquivos desmarcados, o trecho deles continua seco mesmo no concluído. Os dois vêm vazios durante a conferência, com erro e sem metadados, porque a librqbit não tem o mapa nesses estados.

Limite da v1: torrent sem pares ocupa a vaga dele. Com máximo de 2 e os dois primeiros sem pares, os de baixo esperam. A linha mostra "sem pares" quando o torrent está baixando com zero pares, e o detalhe traz a dica de mover na fila ou pausar. O motivo de não pular sozinho está em Decisões.

**Remover.** Sem apagar: lê o enviado, esquece o torrent na librqbit (`delete(id, false)`), apaga as duas cópias do `.torrent`, o `.bitv` e a entrada, mesmo que ele esteja "com erro" e fora da librqbit. Apagando: o apagar da librqbit não é usado, porque apaga todos os arquivos listados no torrent, inclusive o que já existia e a pessoa não escolheu (medido: `notas.txt`), e só registra em log quando não consegue (`session.rs:1752`). O motor esquece o torrent e apaga ele mesmo, com `remove_file`, cada arquivo do torrent dentro do destino, menos os que estão em `preexisting` e não estão escolhidos; depois remove as pastas que ficaram vazias, do destino para dentro. O que não deu para apagar volta em `NotDeleted` com caminho e motivo. O torrent sai da lista nos dois casos.

**Verificar de novo.** Lê o enviado, esquece na librqbit e adiciona de novo com a nossa cópia do `.torrent`, o mesmo destino e a mesma escolha; a conferência inicial refaz os hashes. A entrada em `seedpace.json` não sai em momento nenhum. A readição passa outra vez pela conferência do destino: arquivo que cresceu é recusado, e pasta do torrent que já existiu e sumiu é erro, em vez de ser recriada para baixar tudo de novo. Se a readição falhar (disco externo desligado) ou o processo morrer entre os dois passos, o item continua na lista como "com erro", e "Tentar de novo" (`resume`) repete a adição. Abrir o app usa o mesmo caminho para cada torrent.

**Abrir e fechar.** `open` pega a trava, lê `seedpace.json` e olha a marca `session_open`. Se ela já estava ligada, a sessão anterior não fechou direito: o motor apaga todos os `.bitv` da pasta de estado antes de criar a sessão, o que força a conferência completa de cada torrent, que aparece como "verificando". Depois grava a marca ligada (com `sync`), tira o `session.json` da librqbit do caminho (vira `session.json.previous`), cria a sessão vazia, adiciona cada torrent do nosso estado e liga o laço. Com o `.bitv` no lugar, a retomada continua rápida. Quem falha ao entrar (disco desligado, pasta sumida, arquivo que cresceu) perde o `.bitv` e é conferido por inteiro quando voltar. `close` lê o enviado, grava o estado, para a sessão, faz `sync` dos arquivos escritos desde a abertura, apaga o `.bitv` de quem está "com erro" ou tem arquivo que sumiu ou que o disco não confirmou, e só então desliga a marca (se o `.bitv` não puder ser apagado, ela fica ligada); se o prazo de 5 s estourar, a marca fica e a próxima abertura confere tudo. Motivo: a librqbit faz `sync_all` do `.bitv` (`bitv.rs:91`) e nunca dos dados, e ao reabrir confere só uma amostra, um pedaço por arquivo e alguns sorteados (`initializing.rs:100-131`). Medido pela revisão: com o `.bitv` gravado e os últimos 2,5 MiB de um arquivo zerados, 10 de 10 reaberturas voltaram com `finished=true` e o arquivo estragado.

**Janela.** O `app` sobe o `Engine` numa thread com runtime tokio. A ponte assina os retratos; a cada um novo chama `request_repaint()`. Sem retrato novo e sem entrada, a janela não redesenha. Ações da tela viram pedidos num canal; erros voltam como aviso na barra inferior. O `Details` é pedido só para o torrent selecionado, a cada segundo.

**CLI.** Abre o `Engine` no próprio processo.

| Comando | O que faz |
|---|---|
| `seedpace files <fonte>` | lista nome, tamanho e índice dos arquivos |
| `seedpace download <fonte>... [--dir P] [--only 0,2] [--stopped] [--use-existing] [--until-ratio R] [--exit-when-done]` | adiciona e roda mostrando o progresso. Magnet entra por `add_magnet`, com a pasta e os arquivos guardados |
| `seedpace run` | roda a sessão guardada até Ctrl-C |
| `seedpace list` | mostra o último retrato gravado, sem abrir o motor |
| `seedpace pause\|resume\|verify <id>`, `remove <id> [--delete-files]`, `queue <id> <posição>` | muda e grava; a posição 1 é o topo. Detalhes em `docs/cli.md` |
| `seedpace limit [--down N] [--up N]`, `create <caminho> --tracker URL -o arquivo.torrent` | ajustes e criação |

Globais: `--state <pasta>`, `--local-only <porta>`, `--json`. `<id>` aceita prefixo único do hash. Saída: 0 certo; 1 erro, inclusive `<id>` que não existe, destino ocupado sem `--use-existing` e arquivo que não deu para apagar (listado no erro); 2 uso; 3 estado em uso por outro processo.

## Decisões

| Decisão | Alternativas | Escolha e motivo |
|---|---|---|
| Motor | Motor próprio; `cratetorrent` (parado); `libtorrent` em C++ por FFI (quebra o "tudo em Rust") | **`librqbit` 9.1.0**, Apache-2.0. O protótipo passou em tudo que a v1 precisa: `.torrent`, magnet, listar, escolher e trocar arquivos, pausar, limite global ao vivo, estado, bytes, velocidade, tempo, mapa de pedaços e retomada depois de `abort()`. Compilada sem as features padrão, com `rust-tls`: sem API HTTP, sem interface web, sem OpenSSL |
| O que fica por nossa conta | Pedir no upstream e esperar | **Fila, meta de ratio, enviado acumulado, "na fila", "buscando metadados", validação de caminho, pasta própria de cada torrent, conferência do destino, apagar só o que é do torrent, cópia do `.torrent` e marca de sessão aberta.** Funções puras no `core` e cuidado com disco no `engine`, sobre `pause`/`unpause`/`delete`. Não é um motor |
| Limite por torrent | Recriar o torrent para trocar o limite | **Fora da v1.** A librqbit só aceita na hora de adicionar |
| Verificar de novo | API privada | **Esquecer e adicionar de novo** sobre os mesmos arquivos, com a nossa cópia do `.torrent`. A entrada do torrent no nosso estado não sai: falha no meio vira "com erro", nunca sumiço |
| Interface | `iced` 0.14 (sem AccessKit no upstream; última versão de 12/2025); `slint` 1.19 (GPL-3.0 ou licença própria, atrito com Apache-2.0); `gpui` 0.3 (acessibilidade recente, API instável); webview | **`egui`/`eframe` 0.38.1.** Medido: 10.000 linhas a 0,13 ms por quadro, linha com papel, nome e foco na árvore do AccessKit, teclado, tema próprio e imagem sem janela. É a mesma do `puxa`. Webview descartado: não foi preciso |
| Lista | `TableBuilder` do `egui_extras` | **Lista própria** sobre `ScrollArea::show_rows`: a `TableBuilder` não cria nó de linha para o leitor de tela e não deixa desenhar o mapa de pedaços na linha. Sem `egui_extras` |
| Domínio em crate | Módulo dentro do motor, com teste que proíbe imports | **Crate `core`**: o compilador garante a pureza e a tela depende dele sem compilar a librqbit |
| Tela em crate | Tudo no `app` | **Crate `ui`**: teste de tela compila em 1 min em vez de 5 e não quebra quando o motor está em obra |
| Persistência | Só a da librqbit; SQLite; só a nossa (sem fastresume: reconferir tudo ao abrir) | **As duas, com papéis separados.** A librqbit guarda o que é dela (`session.json`, o `.torrent` dela, mapa de pedaços) e dá a retomada rápida depois de fechamento normal. `seedpace.json` guarda a intenção: ordem, pausado por quem, destino, arquivos escolhidos, `preexisting`, enviado acumulado, datas, magnets pendentes (com a `AddOptions`, se houver), marca de sessão aberta e config. Teto: regravar o JSON inteiro fica caro perto de 50 mil torrents; aí migra para SQLite |
| Cópia do `.torrent` | Usar a que a librqbit guarda | **`torrents/<hash>.torrent` nosso**, gravação atômica, escrito antes de adicionar e apagado só quando a pessoa remove. O `delete` da librqbit apaga o `.torrent` e o `.bitv` dela (`session_persistence/json.rs`); medido: a pasta de estado ficou só com `session.json`. Sem a cópia, torrent vindo de magnet ou de site privado não se recupera |
| Reconciliar ao abrir | Deixar a librqbit restaurar o `session.json` dela e comparar as duas listas | **O nosso estado manda.** Cada torrent dele é adicionado pela nossa cópia; se falhar, fica na lista "com erro". O que só está no `session.json` é adotado, parado. A librqbit não restaura sozinha porque recriaria pasta que sumiu, cortaria arquivo que cresceu com o app fechado e ficaria presa buscando um `.torrent` que faltasse |
| Instância única | Arquivo com PID | **`File::try_lock` da biblioteca padrão** num arquivo da pasta de estado: o sistema solta a trava se o processo morrer |
| CLI com o app aberto | API local, socket | **Recusa com código 3.** Controlar o app aberto fica fora da v1. `list` lê o último retrato gravado |
| Identificador | Número da sessão da librqbit | **Info hash**: não muda ao reabrir |
| `.torrent` por URL | Aceitar `http(s)` | **Não na v1**: a librqbit lê a resposta sem teto |
| Rede padrão | Tudo ligado | DHT e LSD ligados, **UPnP desligado** (mexe no roteador; a pessoa liga em Ajustes), porta sorteada no primeiro uso e guardada. Trocar a rede vale ao reabrir; limites valem na hora |
| Diálogo de arquivo | Navegador de pastas próprio | **`rfd` 0.18.0** (diálogo do sistema), mais um campo de texto, que atende teclado e teste |
| Ícones | SVG com `resvg`; crate `egui-phosphor` | **Fonte Phosphor 2.1 (MIT) embutida**, com os códigos usados numa lista só. Igual ao `puxa` |
| Senhas | `keyring` já na v1 | **Nenhum segredo na v1** (sem proxy com senha). Entrou proxy, a senha vai para o chaveiro |
| Captura de tela | `screencapture` (pede permissão e pode pegar a tela do dono) | **A janela fotografa a si mesma** (`ViewportCommand::Screenshot`): `--print arquivo.png` e `--record pasta` |
| Pasta do torrent | Passar só a pasta escolhida (a librqbit solta os arquivos nela, sem subpasta) | **`<pasta>/<nome do torrent>` montado e validado por nós** para vários arquivos, mostrado na prévia. Dois torrents com `cover.jpg` deixam de cair no mesmo lugar |
| Arquivo que já existe no destino | `overwrite: false` (recusa também semear o que a pessoa tem e "Verificar de novo"); `overwrite: true` sem conferir (medido: arquivo alheio cortado, sem aviso) | **Conferência nossa antes, `overwrite: true` depois.** Existente só com confirmação explícita; existente maior e destino de outro torrent, nunca. A confirmação chega pelo erro `DestinationOccupied` de `add`: um caminho só para a janela e para o CLI |
| Apagar arquivos | `delete(id, true)` da librqbit | **Apagar é nosso.** Ela apaga o que já existia e não foi escolhido e esconde a falha em log. Com `remove_file` nosso, a lista do que apagar e o erro ficam na nossa mão |
| Queda de energia | `sync` dos dados a cada pedaço (a librqbit não expõe e custaria velocidade); confiar na amostra dela | **Marca de sessão aberta**: fechamento sujo apaga os `.bitv` e força a conferência completa. Custo aceito: depois de qualquer queda, inclusive `kill -9`, todos os torrents são conferidos por inteiro, o que leva minutos em torrents grandes. Fechamento normal mantém a retomada rápida |
| Enviado acumulado | Tratar o contador da librqbit como da sessão | **Soma de diferenças** em função pura, com leitura antes de cada `pause`, `delete` e `close`. O contador é só do período ativo e zera a cada pausa |
| Resposta do tracker HTTP | Aceitar como limite conhecido (o dono pediu limite no que vem da rede); cópia da librqbit inteira | **Cópia local só de `librqbit-tracker-comms` 9.1.0**, ligada por `[patch.crates-io]`: a resposta é lida em partes com teto de 1 MiB e cada pedido tem prazo de 30 s. São cerca de dez linhas em `tracker_comms.rs`, marcadas no arquivo, descritas em `third_party/librqbit-tracker-comms/ALTERACOES.md` e citadas no `NOTICE`. O original lê com `response.bytes().await` sem teto (`tracker_comms.rs:293-297`) num cliente sem prazo (`session.rs:713-732`). Teto: ao subir a versão da librqbit, refazer a cópia; some quando o upstream aceitar a correção |
| Regras de nome do Windows | Valer em todos os sistemas (recusa torrent legítimo com pasta `E.T.` ou arquivo com `:` no macOS e no Linux) | **Só no Windows.** `core::path` recebe as regras por parâmetro (`Rules::unix()`, `Rules::windows()`, `Rules::for_this_system()`), então as do Windows são testadas aqui |
| Torrent sem pares na fila | Não contar como ativo quem está há minutos sem receber byte | **Limite declarado na v1**, com "sem pares" na linha e a dica no detalhe. Pular sozinho exige iniciar e pausar outros torrents a cada mudança, e cada pausa derruba conexões; é o mesmo padrão do qBittorrent, que só ignora torrents lentos se a pessoa ligar a opção. Fica em `docs/primeiras-tarefas.md` |

Dependências diretas, todas em `[workspace.dependencies]` e travadas com `=`: `librqbit` 9.1.0 (sem features padrão, `rust-tls`), `librqbit-tracker-comms` 9.1.0, `url` 2.5.9, `tokio` 1.55.0, `icu_normalizer` 2.4.0, `serde` 1.0.230, `serde_json` 1.0.157, `tracing` 0.1.45, `tracing-subscriber` 0.3.24, `directories` 6.0.0, `clap` 4.6.10, `egui` 0.38.1 (`default_fonts`), `eframe` 0.38.1 (`accesskit`, `clipboard`, `wayland`, `wgpu`, `x11`), `rfd` 0.18.0 e `image` 0.25.10; só em teste: `egui_kittest` 0.38.1 (`snapshot`, `wgpu`), `sha2` 0.11.3, `tempfile` 3.27.0 e `futures` 0.3.34. `[patch.crates-io]` troca `librqbit-tracker-comms` pela cópia em `third_party/librqbit-tracker-comms`, na mesma versão 9.1.0 e fora dos membros do workspace.

## Segurança

- **Caminho.** O nome do torrent e o de cada arquivo passam por `core::path` antes de qualquer escrita. Em todos os sistemas recusa: componente vazio, `.`, `..`, separador (`/` ou `\`) dentro do componente, caminho absoluto, caractere de controle e componente acima de 255 bytes. Só com as regras do Windows recusa também `:` (o que cobre `C:`), nome reservado (`CON`, `NUL`, `COM1`...) e ponto ou espaço no fim. Depois de juntar com a pasta escolhida, confere que o resultado começa nela e que nenhum trecho já existente é link simbólico para fora. A librqbit recusa `..` e separador por conta própria; o resto é nosso.
- **Arquivo da pessoa.** Nenhum arquivo que já existe é aberto para escrita sem confirmação, e nenhum é cortado: ver os passos de Adicionar. Um torrent não escreve no destino de outro.
- **Leitura limitada.** `.torrent` em disco: 32 MiB, conferido pelo tamanho antes de ler. Metadados de magnet: 32 MiB, da librqbit. Resposta de tracker HTTP: 1 MiB e 30 s por pedido, na cópia corrigida de `librqbit-tracker-comms`; passou disso, o pedido falha e o torrent segue com os outros trackers e meios. Cada tracker entrega no máximo 1.000 endereços novos a cada 10 minutos, porque a librqbit guarda todos, e o HTTP não é chamado de novo em menos de 1 s. Tracker UDP responde em datagrama, que já tem tamanho máximo. Sem `.torrent` por URL.
- **Superfície.** Nenhuma porta de controle: a API HTTP da librqbit não é compilada. A única porta aberta é a do protocolo.
- **Segredos.** A v1 não guarda senha. URL de tracker pode trazer chave pessoal: nunca vai para log nem para a lista (a tela mostra só o host). Pasta de estado com permissão 0700 no Unix.
- **Apagar.** "Remover apagando" apaga só os arquivos do torrent, dentro do destino dele, e poupa o que já existia e não foi escolhido. O que já existia e foi escolhido é apagado como o resto. A confirmação mostra a pasta, lista o que já estava nela e vai ser apagado e o que já estava e fica, e vem desmarcada. O que não foi apagado aparece como erro.
- **Testes.** `Network::local_only`: escuta em `127.0.0.1`, porta anunciada explícita, DHT, LSD e UPnP desligados. Com a escuta em loopback, o motor só chama tracker com endereço `127.0.0.0/8` escrito na URL, sem proxy nem redirecionamento (cópia de `librqbit-tracker-comms`), e só aceita par dessa faixa (na mesma cópia e na lista de permitidos da librqbit, que cobre o PEX). Um teste falha se a suíte montar outra rede.
- **Cadeia de dependências.** `Cargo.lock` no repositório, `--locked` em tudo, `cargo-deny` no CI para licença e alertas, `licencas-terceiros.md` gerado do `cargo metadata`.
- **Privacidade do tráfego.** Sem criptografia de protocolo (MSE): fica nos limites conhecidos do README.
- **GPL.** Nada do código do qBittorrent. O estudo dele só usou textos e chaves visíveis.

## Falhas

| Falha | Comportamento |
|---|---|
| Processo morto no meio ou queda de energia | A marca de sessão ficou ligada: ao abrir, os `.bitv` são apagados e cada torrent é conferido por inteiro ("verificando"); pedaço que não chegou ao disco é baixado de novo. A retomada depois de `abort()` foi provada no protótipo; a conferência forçada é provada na T2 e na T4 |
| `seedpace.json` ilegível | Carrega o `.bak`; se falhar, guarda como `.corrupt`, adota os torrents do motor parados e avisa. Nunca apaga |
| `session.json` do motor ilegível ou ausente | Não faz diferença: toda abertura readiciona pela nossa cópia do `.torrent` e pela nossa intenção |
| Nossa cópia do `.torrent` sumiu | É refeita a partir da que a librqbit guarda. Sem nenhuma das duas, o item fica "com erro" pedindo o `.torrent`; adicionar o mesmo `.torrent` na mesma pasta o recupera |
| "Verificar de novo" com o destino indisponível, ou queda entre esquecer e adicionar | O item continua na lista como "com erro"; "Tentar de novo" readiciona pela nossa cópia |
| Já existe arquivo com o mesmo nome no destino | Adicionar é recusado com a lista; só segue com a confirmação. Arquivo maior que o do torrent e destino de outro torrent são recusados sempre |
| Não deu para apagar um arquivo | "Remover apagando" devolve a lista do que ficou, com o motivo; o torrent sai da lista. Arquivo maior que o do torrent nunca é apagado e entra nessa lista |
| Tracker devolve resposta gigante ou que não termina | Cortada em 1 MiB ou 30 s; o torrent segue com os outros meios |
| Disco externo sai com o app aberto e só volta depois de fechar | O torrent perde o `.bitv` ao fechar e é conferido por inteiro na volta. Os outros mantêm a retomada rápida |
| Disco cheio, pasta sem permissão ou sumida | Torrent vai para "com erro" com a mensagem; "Retomar" tenta de novo. Os outros seguem |
| Magnet sem pares | Fica "buscando metadados" até a pessoa cancelar; sobrevive a reabrir, com a `AddOptions` se veio do CLI |
| Metadados do magnet chegam sem diálogo aberto | Com `AddOptions` guardada, adiciona. Sem ela, fica "parado" com "Escolher pasta e arquivos" |
| Pausar durante a conferência | A conferência para; o item mostra "parado" (ou "na fila", se foi a fila) e recomeça a conferir ao ser retomado |
| Torrent sem pares no topo da fila | Ocupa a vaga; a linha mostra "sem pares" e o detalhe sugere mover ou pausar. Limite conhecido |
| Porta ocupada | O motor não abre e devolve erro. Sortear outra porta está em `docs/primeiras-tarefas.md` |
| Tracker fora do ar | O torrent segue com os outros meios; a contagem de pares mostra zero |
| Segunda instância | App mostra "o Seedpace já está aberto" e sai; CLI sai com código 3 |
| Fechar a janela | `close()` para a sessão e grava o estado, com prazo de 5 s |
| Pasta escolhida some entre a prévia e o início | Erro na hora de adicionar, nada é gravado |

Não coberto na v1: mover dados, aviso de espaço livre antes de começar, reparo automático de arquivo alterado por fora (a pessoa usa "Verificar de novo") e fila que pula torrent sem pares.

## Direção visual

Turquesa sobre grafite frio, com tema claro neutro. A ideia que só serve a este projeto: **o torrent é um canal de pedaços, e o que chegou aparece como água enchendo o canal.** O progresso de cada linha não é uma barra lisa: é o mapa de pedaços daquele torrent reduzido a 48 células, então dá para ver o que falta e onde. O mesmo desenho, grande, é a peça central do painel de detalhe e a primeira dobra do site.

Movimento com função: a célula acende quando o pedaço chega (mudança de estado) e, ao concluir, uma passada única percorre o canal da esquerda para a direita (o torrent passou a semear). Nada em laço. Com "Reduzir movimento" em Ajustes, as mudanças aparecem sem transição (o egui não lê a preferência do sistema; o site usa `prefers-reduced-motion`).

Composição da janela: barra de ações no topo (adicionar arquivo, colar magnet, retomar, pausar, remover, filtro por nome); lateral com os estados e a contagem de cada um; lista densa no centro (linha de 28 px, cabeçalho que ordena); painel de detalhe embaixo com o canal grande, os arquivos com caixa de marcar e os dados gerais; barra inferior com descida e subida totais, limites, porta e avisos. Cantos de 4 px, borda de 1 px, sem sombra e sem gradiente.

### Tokens

Contraste calculado em 23/12/2026, entre parênteses, sempre contra `surface_2`, que é o pior caso nos dois temas.

| Token | Escuro (padrão) | Claro |
|---|---|---|
| `background` | `#0F1317` | `#F6F7F8` |
| `surface` | `#161B21` | `#FFFFFF` |
| `surface_2` (seleção, cabeçalho) | `#1D242B` | `#E6EBEE` |
| `border` (divisória, sem informação) | `#2A333C` | `#D5DADF` |
| `control_border` (campo, caixa de marcar, contorno do canal) | `#6E7E8A` (3,7) | `#6B7781` (3,8) |
| `text` | `#E6EDF0` (13,2) | `#14181C` (14,9) |
| `text_2` | `#9AA7B0` (6,4) | `#55616B` (5,3) |
| `turquoise` (célula cheia e botão principal) | `#2DD4BF`, com texto `#06211E` (9,1) | `#0F766E`, com texto `#FFFFFF` (5,5) |
| `turquoise_text` (link, foco, número em destaque) | `#2DD4BF` (8,4) | `#0D6B64` (5,3) |
| `track` (célula vazia; cheia contra vazia passa de 3:1) | `#2A333C` | `#D5DADF` |
| `seeding` | `#7DD3FC` (9,4) | `#075985` (6,3) |
| `verifying` | `#F2C14E` (9,3) | `#7A4D00` (6,1) |
| `error` | `#FF8A80` (6,9) | `#B42318` (5,5) |

Os valores finais e o contraste são de quem implementa: um teste calcula a razão de cada par texto e fundo e falha abaixo de 4,5:1 (3:1 para borda de controle e anel de foco).

- **Título:** Schibsted Grotesk 600 (OFL-1.1), no nome do torrent do painel de detalhe, nos títulos de diálogo e na tela vazia. É a única fonte da página.
- **Texto:** Instrument Sans 400 e 600 (OFL-1.1). **Números, hash e tamanhos:** JetBrains Mono 400 e 500 (OFL-1.1), para as colunas não dançarem.
- O egui lê TTF e OTF, não WOFF2: o app registra as três antes do primeiro quadro, embutidas de `assets/fonts/`. Origem, versão, SHA-256 e licença estão em `assets/README.md`. As do egui ficam de reserva para outros alfabetos. O site usa o WOFF2 da Schibsted em `site/fonts/`, com a licença junto.
- Tamanhos no app: 12 legenda, 13 corpo e lista, 15 ênfase, 22 título. Espaços: 4, 8, 12, 16, 24.
- Ícones: Phosphor, um conjunto só. Botão só com ícone tem nome acessível.
- Estado nunca depende só de cor: ícone e texto acompanham.

### Telas e estados

- **Lista:** vazia (instrução de abrir um `.torrent` ou colar um magnet, com os dois botões), com dados, com 10.000 itens, com nome longo (cortado no meio, completo na dica e no leitor de tela), filtrada sem resultado.
- **Detalhe:** buscando metadados (com "Cancelar"), aguardando escolha (com "Escolher pasta e arquivos"), verificando, baixando, baixando sem pares (com a dica de mover na fila ou pausar), semeando, parado, na fila (com a posição), concluído (com "Abrir pasta"), com erro (motivo e "Tentar de novo").
- **Adicionar:** prévia com nome, tamanho, pasta (campo e botão) e a pasta final por extenso (`pasta/nome-do-torrent`), árvore de arquivos com caixas e soma do escolhido, "adicionar parado", "no topo da fila"; aviso de arquivos que já existem, com a lista e a caixa "usar os arquivos que já estão aqui", desmarcada; recusa sem saída quando o arquivo existente é maior ou o destino é de outro torrent; erro de torrent recusado com o motivo; vários `.torrent` de uma vez.
- **Remover:** confirmação com a pasta e a caixa "apagar também os arquivos", desmarcada; ao marcar, a lista dos arquivos que já existiam e também serão apagados (os escolhidos) e a dos que vão ficar.
- **Ajustes:** pasta padrão, fila, limites, meta de ratio, rede (porta, DHT, LSD, UPnP, com "vale ao reabrir"), tema, reduzir movimento.

Teclado: setas, Home, End e PageUp/PageDown andam na lista; Shift estende a seleção; Cmd/Ctrl+A seleciona tudo; Cmd/Ctrl+O abre `.torrent`; Cmd/Ctrl+V na lista cola magnet; Espaço pausa e retoma; Delete remove; Cmd/Ctrl+F filtra; Cmd/Ctrl+vírgula abre Ajustes; Esc fecha diálogo; Tab percorre tudo.

Leitor de tela: cada linha é um nó `Role::Row` com nome composto ("nome, estado, 42%, 1,2 MiB/s, restam 3 min") e seleção marcada com `set_selected` (o `WidgetInfo::selected` do egui vira `toggled`). O canal é um `ProgressIndicator` com nome "128 de 160 pedaços".

## Como a tela é provada

- `egui_kittest` roda a interface real sem janela: acha controles pelo nome acessível, reprova controle sem nome, simula teclado e gera imagem. Os testes de árvore e de teclado rodam nos três sistemas; a comparação de imagem só no macOS.
- `seedpace-app --print arquivo.png` e `--record pasta`: a janela real fotografa a si mesma, sem permissão de gravação de tela e sem capturar a tela do dono. `--smoke` abre, desenha 60 quadros e sai com código 0. `--script "passos"` opera a janela sozinha (tecla, texto, colar, tema, tamanho, foto).
- Leitor de tela de verdade (VoiceOver, NVDA) depende do dono: ligar o VoiceOver muda ajuste do macOS.
- Windows e Linux: o CI compila, testa e guarda os binários. A janela nesses sistemas fica "não testada" até alguém abrir.

## Não medido no planejamento (23/12/2026)

Janela real do `eframe` neste Mac, VoiceOver falando, comportamento com disco cheio, o ataque de tracker hostil (a leitura sem teto está no código; o ataque não foi executado), dezenas de torrents ao mesmo tempo, compilação no Windows e no Linux. Cada item tem tarefa no plano (T1, T2, T6, T7, T8 e T9); o que já foi provado desde então está em `docs/validacao.md`.
