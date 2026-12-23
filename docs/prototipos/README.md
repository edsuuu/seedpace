# Protótipos do planejamento (23/12/2026)

Descartáveis. Serviram para escolher o motor e a biblioteca de interface antes do plano. Não fazem parte do produto e não são compilados pelo workspace. Rodados em macOS ARM64, Rust 1.97.1, só em `127.0.0.1`, com arquivos gerados na hora.

Para repetir: criar um pacote Cargo vazio em pasta temporária, copiar o arquivo para `src/main.rs` e usar as dependências abaixo.

## Motor: librqbit 9.1.0 (`motor.rs`, `retomada_tracker.rs`)

```toml
librqbit = { version = "=9.1.0", default-features = false, features = ["rust-tls"] }
tokio = { version = "1", features = ["rt-multi-thread", "macros", "time", "fs"] }
anyhow = "1"
```

Saída de `motor.rs` (3 arquivos, 40 MiB, pedaços de 256 KiB; semeador, cliente e cliente por magnet no mesmo processo; DHT, trackers e LSD desligados):

```
[criar] ok hash=dd4b77… magnet=magnet:?xt=urn:btih:dd4b77… semeador=Live
[listar] ok arquivos=[("parte-0.bin", 25165824), ("parte-1.bin", 4194304), ("parte-2.bin", 12582912)]
[parado] estado=Paused only_files=Some([0, 2])
[limite] 2 MiB/s pedido, medido 2.50 MiB/s; estado=Live eta=Some("13s") vel=Some("2.00 MiB/s")
[pausa] estado=Paused avançou_parado=0
[mapa pausado] Ok((40, 160))
[mapa ativo] Ok((60, 160))
[retomada] torrents restaurados=1
[retomada] estado=Live antes=15728640 depois=15728640 only_files=Some([0, 2])
[retomada] concluiu_sozinho=false
[seleção] finished=false progresso=15728640 total=37748736 por_arquivo=[15728640, 0, 0]
[ratio] semeador enviou=15728640 total=41943040 ratio=0.38
[magnet] metadados+download ok=true em 401ms nome=Some("conteudo-livre")
[integridade] arquivos de C iguais aos da semente=true
[apagar] pasta existe depois=false
[travessia] recusado=true erro=Some("path traversal detected, \"..\" in filename")
```

Saída de `retomada_tracker.rs` (tracker HTTP próprio de 20 linhas; sem par inicial):

```
[tracker] sem peer inicial, baixou 14417920 bytes em 6 s via tracker local
[retomada+tracker] antes=14417920 ao_reabrir=14417920 concluiu=true arquivos_iguais=true estado=Live ratio_semeador=1.01
```

Com `std::process::abort()` no meio (argumento `1`) e reabertura (argumento `2`):

```
[queda] abortando com 14417920 bytes
[queda] ao_reabrir=26214400 concluiu=true arquivos_iguais=true
```

O que isso prova e o que ensinou:

| Pergunta | Resposta medida |
|---|---|
| `.torrent` e magnet | Sim. Magnet resolve metadados pelo par, sem DHT |
| Listar antes de iniciar | Sim, `list_only` |
| Escolher arquivos e trocar depois | Sim, `only_files` e `update_only_files`. `total_bytes` passa a ser o dos escolhidos. O arquivo não escolhido é criado com 0 byte |
| Pausar e retomar | Sim |
| Limite | Global, trocado ao vivo. A média de 4 s deu 2,5 para 2 pedidos: há uma rajada de 1 s de cota no começo. Por torrent só na hora de adicionar: fora da v1 |
| Ratio | `uploaded_bytes` existe; parar por ratio é nosso (pausar). O contador é só do período ativo: `stats()` devolve 0 quando o torrent não está `Live` e ele recomeça a cada retomada (`torrent_state/mod.rs:517` e `544`). Medido na revisão: 42.991.616 ativo, 0 depois de pausar, 0 depois de retomar. O acumulado, entre pausas e entre sessões, é nosso |
| Estado por torrent | `Initializing`, `Live`, `Paused`, `Error`, mais `finished`. "Na fila" e "buscando metadados" são nossos |
| Mapa de pedaços | Sim, inclusive pausado |
| Retomada | Sim, com fechamento normal e com `abort()`, casos em que o cache do sistema sobrevive. Guarda `session.json`, `<hash>.torrent` e `<hash>.bitv`. Queda de energia não está coberta: só o `.bitv` recebe `sync_all` (`bitv.rs:91`) e a reabertura confere uma amostra (`initializing.rs:100-131`). Medido na revisão: com o `.bitv` gravado e os últimos 2,5 MiB de um arquivo zerados, 10 de 10 reaberturas voltaram com `finished=true` |
| Caminho com `..` | Recusado pelo motor |

Armadilhas que o motor do produto precisa tratar:

1. **Porta anunciada em loopback.** Com escuta em `127.0.0.1` e `announce_port` vazio, o motor anuncia a porta 4240 ao tracker em vez da real. Nos testes, sempre preencher `announce_port`.
2. **Pares iniciais não são gravados.** Depois de reabrir, quem acha os pares é o tracker, a DHT ou o LSD. Teste de retomada precisa do tracker local.
3. **Magnet bloqueia.** `add_torrent` com magnet só volta quando acha os metadados. Sem par, espera para sempre: precisa de estado próprio e de cancelamento.
4. **Sem teto em HTTP.** A resposta do tracker HTTP e o `.torrent` por URL são lidos com `response.bytes()`, sem limite, num cliente sem prazo (`librqbit-tracker-comms`, `tracker_comms.rs:293-297`; `session.rs:713-732`). A v1 não aceita URL `http(s)` e corrige o caso do tracker numa cópia local da crate. O ataque em si não foi executado.
5. **Sem MSE, sem v2 puro, sem reconferência pública.** "Verificar de novo" é esquecer e adicionar de novo sobre os mesmos arquivos.
6. **`C:` e nomes reservados do Windows** não são barrados pelo motor: a validação de caminho é nossa.

Achadas na revisão do plano (23/12/2026), conferidas no código da 9.1.0; os números são da revisão:

7. **`output_folder` não cria a subpasta do torrent** (`session.rs:1299-1304`). Um torrent de 3 arquivos em `Downloads` caiu solto na pasta, sem `album/`. O destino final é montado por nós.
8. **`overwrite`.** Com `false`, adicionar sobre arquivo que existe falha com "File exists", o que impede semear o que já existe e verificar de novo. Com `true`, um `leia-me.txt` alheio de 3 MiB foi cortado para 1 MiB sem aviso (`set_len` em `initializing.rs:275`). A conferência do destino é nossa, antes.
9. **`delete(id, true)` apaga todos os arquivos listados no torrent**, inclusive um `notas.txt` que já existia e não tinha sido escolhido, e só registra em log quando não consegue apagar (`session.rs:1752`). Apagar é nosso.
10. **`delete` apaga também o `.torrent` e o `.bitv`** (`session_persistence/json.rs`): a pasta de estado ficou só com `session.json`. Quem precisa readicionar guarda a própria cópia.
11. **`Initializing { paused: true }` tem dois sentidos.** Torrent adicionado parado está conferindo de verdade; torrent pausado durante a conferência parou de conferir e fica nesse estado até ser retomado (`torrent_state/mod.rs`, `start` e `pause`).

## Interface: egui 0.38.1 (`tela.rs`)

```toml
egui = { version = "=0.38.1", features = ["default_fonts"] }
egui_kittest = { version = "=0.38.1", features = ["wgpu", "snapshot"] }
image = { version = "0.25", default-features = false, features = ["png"] }
```

Sem abrir janela: o `egui_kittest` roda a interface, entrega a árvore do AccessKit (a mesma que o `eframe` passa ao VoiceOver, ao UI Automation e ao AT-SPI) e renderiza por `wgpu` fora da tela.

```
[lista] 10000 linhas, quadro médio 129µs (lógica + layout, sem GPU)
[a11y] nós Row na árvore=23 primeiro=Some("conteudo-livre-00000.iso, baixando, 0%, 0 KiB/s, restam 0 min") selecionado=None
[a11y] botões=2
[teclado] 5x seta para baixo -> sel=5
[teclado] End -> sel=9999 visível_na_árvore=true
[teclado] 3x Tab -> linha com foco=Some(Some("conteudo-livre-00000.iso, baixando, 0%, 0 KiB/s, restam 0 min"))
[tema] png 2000x1280 salvo
```

Imagem: `docs/evidencias/prototipo-tela.png`.

| Pergunta | Resposta medida |
|---|---|
| Tabela longa | 10.000 linhas a 0,13 ms por quadro com `ScrollArea::show_rows`; só as 23 visíveis entram na árvore |
| Teclado | Setas, Home, End e PageUp/PageDown por código nosso (30 linhas); Tab chega nas linhas |
| Leitor de tela | Cada linha vira nó `Role::Row` com nome composto e foco. Botões saem prontos |
| Tema próprio | Cores, raio, espaçamento e desenho da linha são nossos; a imagem não parece egui de fábrica |

Armadilhas:

1. `WidgetInfo::selected` vira `toggled` na árvore, não `selected`. Marcar a seleção com `ctx.accesskit_node_builder(id, |n| n.set_selected(true))`.
2. A `TableBuilder` do `egui_extras` não cria nó de linha (a resposta da linha é a união das células). A lista do produto é própria, como no protótipo.
3. Depois de mudar a rolagem, o `Harness::run` precisa de mais passos (`run_steps`).
4. Não medido aqui: janela real do `eframe`, VoiceOver falando e a interface no Windows e no Linux.
