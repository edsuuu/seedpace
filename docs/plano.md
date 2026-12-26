# Correnteza: plano

> **Nota de 26/12/2026.** Este é o plano aprovado em 23/12/2026 e fica como foi escrito, com os nomes da época. O projeto virou Seedpace e o código passou para o inglês. A arquitetura de hoje está em [arquitetura.md](arquitetura.md) e a linha de comando em [cli.md](cli.md).
>
> | No plano | Hoje |
> |---|---|
> | Correnteza, `correnteza`, `correnteza-app` | Seedpace, `seedpace`, `seedpace-app` |
> | `crates/nucleo`, `crates/motor`, `crates/tela` | `crates/core`, `crates/engine`, `crates/ui` (`cli` e `app` não mudaram) |
> | `terceiros/`, `tests/apoio` | `third_party/`, `tests/support` |
> | `nucleo`: `contrato`, `estado`, `fila`, `caminho`, `formato` | `core`: `contract`, `state`, `queue`, `path`, `format` |
> | `motor`: `guarda`, `controle`, `motor` | `engine`: `store`, `control` e `destination`, `engine` |
> | `Motor`, `Fonte`, `Previa`, `Adicao`, `Resumo`, `Retrato`, `Detalhe`, `Rede`, `Erro` | `Engine`, `Source`, `Preview`, `AddOptions`, `Summary`, `Snapshot`, `Details`, `Network`, `Error` |
> | `Tela::desenhar`, `Entrada`, `Pedido` | `Screen::draw`, `FrameData`, `Request` |
> | `abrir`, `previa`, `adicionar`, `adicionar_magnet`, `pausar`, `retomar`, `remover`, `escolher_arquivos`, `verificar`, `mover_na_fila`, `configurar`, `fechar` | `open`, `preview`, `add`, `add_magnet`, `pause`, `resume`, `remove`, `select_files`, `verify`, `move_in_queue`, `configure`, `close` |
> | `arquivos`, `baixar`, `rodar`, `lista`, `pausar`, `retomar`, `verificar`, `remover`, `fila`, `limite`, `criar` | `files`, `download`, `run`, `list`, `pause`, `resume`, `verify`, `remove`, `queue`, `limit`, `create` |
> | `--estado`, `--so-local`, `--pasta`, `--so`, `--parado`, `--usar-existentes`, `--ate-ratio`, `--sair-ao-concluir`, `--apagar-arquivos`, `--descida`, `--subida` | `--state`, `--local-only`, `--dir`, `--only`, `--stopped`, `--use-existing`, `--until-ratio`, `--exit-when-done`, `--delete-files`, `--down`, `--up` |
> | `--fumaca`, `--filme`, `--roteiro` | `--smoke`, `--record`, `--script` |
> | `correnteza.json`, `retrato.json`, `sessao_aberta`, `ja_existiam`, `aguarda_escolha` | `seedpace.json`, `snapshot.json`, `session_open`, `preexisting`, `awaiting_choice` |
> | `scripts/fumaca.sh`, `evidencias.sh`, `licencas.py` | `scripts/smoke.sh`, `evidence.sh`, `licenses.py` |
> | `scripts/site-prints.sh` | apagado: a foto da página vem do workflow `Page` |
> | `site/midia/`, `site/fontes/`, `lista-*.png`, `janela-*.png` | `site/media/`, `site/fonts/`, `list-*.png`, `window-*.png` |
> | Bricolage Grotesque | Schibsted Grotesk |

Nove tarefas. Ler antes `docs/objetivo.md`, `docs/arquitetura.md` e `docs/prototipos/README.md` (as armadilhas do motor e do egui estão lá). A T9 nasceu da divisão da T2 na revisão do plano; fica entre a T2 e a T4 e manteve o número para as outras não mudarem.

## Regras para todas

- Comandos a partir da raiz do projeto, escritos por extenso. Compilação e suíte: `CARGO_BUILD_JOBS=2 python3 ../programa/bin/vez pesado 3 <comando>`. Janela, navegador sem janela e captura: `python3 ../programa/bin/vez tela 1 <comando>`. Não guardar o prefixo em variável: o zsh desta máquina não separa a variável em palavras (`$VEZ pesado 3 ...` falha com "no such file or directory") e ela não passa de uma chamada do agente para a outra. Todo script em `scripts/` começa com `#!/bin/sh`.
- Rede só em `127.0.0.1`, portas 4250 a 4259: tracker de teste em 4250, semeador em 4251, clientes de 4252 a 4258, tracker hostil em 4259. Os testes que usam porta rodam um de cada vez (trava única em `tests/apoio`). DHT, LSD e UPnP desligados em teste e na demonstração.
- Temporário só em `mktemp -d /private/tmp/correnteza-XXXXXX`, apagado no fim por `trap`. Processo aberto por script ou teste é encerrado pelo PID, também quando falha.
- Sempre `--locked`. Dependência nova só com motivo em `docs/decisoes.md`. `Cargo.toml` e `Cargo.lock` só são editados por quem o plano autoriza.
- Nenhum caminho pessoal em arquivo, saída gravada, print ou commit. Nomes de conteúdo inventados e neutros (`fotos-da-serra`, `disco-ao-vivo-flac`, `distribuicao-exemplo.iso`), nunca marca ou obra de terceiros.
- Cada tarefa termina com `cargo fmt --check` e `cargo clippy --locked -- -D warnings` limpos nas crates que tocou e com commits pequenos só dos próprios arquivos.
- Só se declara que funciona o que foi executado. O resto vai como "não testado" em `docs/decisoes.md`.
- Teste que mexe em arquivo da pessoa confere o conteúdo por SHA-256 antes e depois, não só a existência.

## Ordem e paralelismo

```
T1 ─┬─ T2 ── T9 ── T4 ─┐
    └─ T3 ─────────────┴─ T5 ─┬─ T6 ─┐
                              └─ T7 ─┴─ T8
```

Em paralelo rodam a T3 com a T2, a T9 e a T4, e a T6 com a T7. Nenhum par edita os mesmos arquivos: T2, T9 e T4 ficam em `crates/motor`, `crates/cli` e `terceiros/`, uma depois da outra; T3 fica em `crates/tela` e `assets`, que só dependem do `nucleo`; T7 não compila nem edita `crates/`.

---

### T1. Fio de ponta a ponta: um torrent local baixado aparece no CLI e na janela

- **Papel:** dev-back. **Modelo:** opus. **Effort:** high. **Depende de:** nada.
- **Arquivos:** `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `.gitignore`, `crates/nucleo/**`, `crates/motor/**`, `crates/cli/**`, `crates/tela/**`, `crates/app/**`, `terceiros/librqbit-tracker-comms/**`, `scripts/fumaca.sh`, `docs/decisoes.md`.
- **Resultado:**
  - Workspace com as cinco crates e todas as dependências da arquitetura travadas com `=`. `terceiros/librqbit-tracker-comms` é a cópia do código da 9.1.0 publicado no crates.io, sem alteração, com a licença, fora dos membros do workspace e ligada por `[patch.crates-io]`. Depois desta tarefa, `Cargo.toml` e `Cargo.lock` só mudam na T2, T9, T4, T5 e T6.
  - `nucleo` inteiro, com teste de unidade:
    - contrato da arquitetura, com `Result` em toda ação e o enum `Erro`;
    - `estado`: a tabela da arquitetura linha por linha, incluindo conferência interrompida pela pessoa (parado) e pela fila (na fila), magnet resolvido sem escolha, item fora do motor e `Paused` incompleto pausado pela meta;
    - `fila`: máximo, ordem, pausado pela pessoa, concluído que semeia sem ocupar vaga, meta de ratio que continua valendo por 10 chamadas seguidas, `escolher_arquivos` limpando a meta, semear sem meta, alvo alterado;
    - `fila::acumular`: contador que cai para zero e recomeça não diminui o acumulado;
    - `caminho`: cada recusa da seção Segurança com `Regras::unix()` e com `Regras::windows()`; `E.T.` e `a: b.txt` aceitos com as regras Unix; destino de torrent de vários arquivos em `<pasta>/<nome>` e de um arquivo em `<pasta>`; conflito entre dois torrents sem diferenciar maiúsculas;
    - `formato`.
  - `motor` mínimo: `abrir` com `Rede::so_local`, `previa` e `adicionar` de `.torrent` já com o destino montado pelo `nucleo::caminho`, laço que publica o `Retrato`, `fechar`. `tests/apoio`: tracker HTTP, gerador de arquivos e trava das portas.
  - `correnteza criar` e `correnteza baixar`.
  - `tela`: `Tela::desenhar` com uma lista simples que mostra nome, estado, progresso, velocidade e tempo de um `Retrato`, e um teste com `egui_kittest`.
  - `app`: janela real com a ponte, `--estado`, `--so-local`, `--fumaca` (60 quadros e sai com 0) e `--print`.
  - Teste do fio: gera 3 arquivos, cria o `.torrent`, semeia, baixa pelo binário do CLI, confere que os arquivos estão em `<pasta>/<nome do torrent>` e compara o SHA-256.
- **Prova:** `CARGO_BUILD_JOBS=2 python3 ../programa/bin/vez pesado 3 sh -c 'cargo build --workspace --locked && cargo test --workspace --locked' && python3 ../programa/bin/vez tela 1 scripts/fumaca.sh` (o script semeia um torrent local, abre a janela com `--fumaca`, confere o código 0 e um PNG não vazio de `--print`, e fecha tudo).
- **Critérios:** 1 (parte local), 2, 13 (regras, no `nucleo`), 22.

### T2. Motor que não perde arquivo nem torrent: adicionar, remover, verificar, magnet, guarda e queda

- **Papel:** dev-back. **Modelo:** opus. **Effort:** high. **Depende de:** T1.
- **Arquivos:** `crates/motor/**`; `Cargo.toml` e `Cargo.lock` só se faltar dependência. Em `crates/nucleo`, só correção com teste, sem mudar o contrato.
- **Resultado:**
  - `adicionar` completo, na ordem da arquitetura: conferência do destino (existente, existente maior, destino de outro torrent), cópia do `.torrent` e `ja_existiam` gravados antes, `overwrite: true` só depois.
  - `remover`: esquecer na librqbit e apagar por conta própria, poupando o que já existia e não foi escolhido; `NaoApagados` com a lista do que ficou.
  - `verificar` pela nossa cópia do `.torrent`; falha na readição deixa o item "com erro" e `retomar` readiciona.
  - Magnet: busca cancelável que não depende de quem pediu, pendente gravado com ou sem `Adicao`, `adicionar_magnet`, `Fonte::Pendente`, `aguarda_escolha`.
  - `pausar`, `retomar` e `escolher_arquivos`, com a marca de conferência interrompida. Id que não existe devolve `NaoEncontrado` em toda ação.
  - `guarda`: `correnteza.json` com gravação atômica e `sync`, `.bak`, trava de instância, pasta 0700, `torrents/<hash>.torrent`, marca `sessao_aberta`. Abrir com a marca ligada apaga os `.bitv` antes de criar a sessão. Reconciliação com a sessão da librqbit ao abrir.
  - Pasta sem permissão leva a "com erro", sem derrubar os outros.
  - Testes de integração em loopback:
    - torrent de 3 arquivos em `Downloads` fica em `Downloads/<nome>`;
    - `leia-me.txt` alheio de 3 MiB no destino: sem `usar_existentes` é recusado e o SHA-256 dele não muda; com `usar_existentes` é recusado como `ArquivoMaior`; arquivo existente igual ao do torrent, com `usar_existentes`, é conferido e semeado;
    - segundo torrent com o mesmo caminho de arquivo que um da lista é recusado;
    - "remover apagando" mantém `notas.txt`, que já existia e não foi escolhido, com o mesmo SHA-256; com arquivo sem permissão de apagar devolve `NaoApagados` e o arquivo continua lá;
    - `verificar` com a pasta de destino indisponível deixa o item "com erro" e `retomar` o recupera quando a pasta volta; estado montado como depois de uma queda entre esquecer e adicionar (item no nosso, ausente no motor) reabre e readiciona;
    - magnet: fechar e reabrir durante a busca mantém o item; metadados sem `Adicao` levam a "parado" com `aguarda_escolha`, e `previa(Fonte::Pendente)` seguida de `adicionar` baixa; com `Adicao` guardada baixa sozinho; cancelar não deixa arquivo;
    - pausar durante a conferência mostra "parado", e retomar volta a "verificando";
    - fechamento sujo: a pasta de estado e a de dados são copiadas com o motor aberto (a marca está ligada na cópia), um trecho já baixado é zerado na cópia, e abrir a cópia mostra "verificando", baixa de novo os pedaços e o SHA-256 confere; depois de `fechar` normal, reabrir não confere tudo;
    - fechar e reabrir no meio do download.
- **Prova:** `CARGO_BUILD_JOBS=2 python3 ../programa/bin/vez pesado 3 cargo test -p correnteza-nucleo -p correnteza-motor --locked`
- **Critérios:** 3, 4, 6 (parado, verificando, com erro, buscando metadados), 10 (no motor), 11 (no motor), 20.

### T9. Motor em regime: fila, ratio que não zera, limites e tracker com teto

- **Papel:** dev-back. **Modelo:** opus. **Effort:** high. **Depende de:** T2.
- **Arquivos:** `crates/motor/**`, `terceiros/librqbit-tracker-comms/**`; `Cargo.toml` e `Cargo.lock` só se faltar dependência. Em `crates/nucleo`, só correção com teste, sem mudar o contrato.
- **Resultado:**
  - Laço aplicando `nucleo::fila`; `mover_na_fila`; `configurar` com máximo e limites trocados ao vivo.
  - Enviado acumulado por diferenças: leitura antes de cada `pause`, `delete` e `fechar`, gravado junto com a mudança de intenção. Meta de ratio sobre o acumulado.
  - Tracker HTTP com teto: em `terceiros/librqbit-tracker-comms/src/tracker_comms.rs`, a resposta é lida em partes até 1 MiB e cada pedido tem prazo de 30 s. O arquivo alterado leva o aviso no cabeçalho, e `terceiros/librqbit-tracker-comms/ALTERACOES.md` traz o diff e o motivo, prontos para o `NOTICE` e para propor ao upstream.
  - `detalhe` com o mapa de pedaços e `canal` de 48 células no `Resumo`.
  - `examples/demo`: tracker e semeador locais com conteúdo de exemplo e subida limitada, que imprime os `.torrent` e os magnets e fecha limpo com Ctrl-C.
  - Testes de integração em loopback:
    - fila: com máximo de 2 e 4 torrents, 2 baixam e 2 esperam; ao concluir um, entra o próximo; mover para o topo muda quem entra; pausado pela pessoa nunca é iniciado; concluído fora das vagas semeia;
    - limite trocado com o download rodando muda a velocidade sem reiniciar;
    - enviado: pausar e retomar duas vezes não diminui; com a meta 1,0 atingida o torrent continua "concluído" depois de 10 ciclos do laço; reabrir não reinicia o acumulado; `retomar` num concluído pela meta volta a semear;
    - tracker hostil em 4259 que devolve 256 MiB e outro que nunca termina: o pedido falha pelo teto ou pelo prazo, e o torrent, que também aponta o tracker bom, conclui.
- **Prova:** `CARGO_BUILD_JOBS=2 python3 ../programa/bin/vez pesado 3 cargo test -p correnteza-nucleo -p correnteza-motor --locked && test -s terceiros/librqbit-tracker-comms/ALTERACOES.md`
- **Critérios:** 6 (baixando, semeando, na fila, concluído), 7, 8, 9, 14 (teto do tracker).

### T3. Interface: sistema visual, lista viva e teclado

- **Papel:** dev-front. **Modelo:** opus. **Effort:** high. **Depende de:** T1.
- **Arquivos:** `crates/tela/**`, `assets/**`, `docs/evidencias/design/**`. Não edita `nucleo`, `motor`, `app`, `Cargo.toml` nem `Cargo.lock`.
- **Resultado:**
  - Tokens dos dois temas com teste de contraste; Bricolage Grotesque, Instrument Sans e JetBrains Mono embutidas com tag, SHA-256 e licença; ícones Phosphor.
  - Componentes: botão, campo, caixa de marcar, aba, dica e aviso, todos com nome acessível e foco visível.
  - Lista própria: cabeçalho que ordena, canal de pedaços de 48 células em cada linha, seleção múltipla, todos os atalhos da arquitetura, nó `Role::Row` com nome composto e `set_selected`. Linha baixando com zero pares mostra "sem pares".
  - Lateral de estados com contagem, barra de ações, barra inferior, tela vazia, filtro sem resultado, nome longo, 10.000 itens.
  - "Reduzir movimento" respeitado.
  - Testes com `egui_kittest`: árvore de acessibilidade sem controle sem nome, teclado, custo do quadro com 10.000 itens.
  - Imagens geradas pelo teste em 960x600, 1280x800 e 1600x1000, nos dois temas, olhadas e corrigidas.
- **Prova:** `CARGO_BUILD_JOBS=2 python3 ../programa/bin/vez pesado 3 cargo test -p correnteza-tela --locked && test "$(ls docs/evidencias/design/lista-*.png | wc -l | tr -d " ")" -ge 12`
- **Critérios:** 15 e 16 (lista), 17, 18, 19 (vazio, nome longo, muitos dados).

### T4. CLI completa e prova de queda do processo

- **Papel:** dev-back. **Modelo:** sonnet. **Effort:** medium. **Depende de:** T9.
- **Arquivos:** `crates/cli/**`, `docs/cli.md`. Pode corrigir `crates/motor` com teste junto.
- **Resultado:** todos os comandos da tabela da arquitetura, `--json` (uma linha por retrato, com o `Resumo` inteiro), `--estado`, `--so-local`, `--usar-existentes`, códigos de saída 0, 1, 2 e 3, progresso legível no terminal. Testes que rodam o binário:
  - `.torrent` e magnet com SHA-256 conferido, `--so`;
  - `kill -9` no meio seguido de `rodar`: mostra "verificando", conclui e o SHA-256 confere; o mesmo com um trecho já baixado zerado antes de reabrir;
  - magnet com `--pasta` e `--so`, processo morto antes dos metadados, `rodar` baixa na pasta e com os arquivos pedidos;
  - `pausar` com id que não existe sai com 1;
  - `baixar` com arquivo alheio de mesmo nome no destino sai com 1 sem `--usar-existentes`, e o arquivo continua igual;
  - `remover --apagar-arquivos` não toca em nada fora da pasta do torrent, mantém o arquivo que já existia e não foi escolhido e, sem permissão de apagar, sai com 1 listando o que ficou;
  - segunda instância com código 3; `lista` sem abrir o motor.
- **Prova:** `CARGO_BUILD_JOBS=2 python3 ../programa/bin/vez pesado 3 cargo test -p correnteza-cli --locked`
- **Critérios:** 2, 3, 4, 10 (`kill -9` e trecho zerado), 11 (CLI), 20.

### T5. Interface ligada ao motor: adicionar, detalhe, remover e ajustes

- **Papel:** dev-front. **Modelo:** sonnet. **Effort:** high. **Depende de:** T3, T4.
- **Arquivos:** `crates/tela/**`, `crates/app/**`, `scripts/evidencias.sh`, `docs/evidencias/design/**`, `docs/evidencias/demo.jsonl`. Pode corrigir `crates/motor` com teste junto.
- **Resultado:**
  - Diálogo Adicionar: prévia, pasta por campo e por `rfd`, pasta final por extenso, árvore de arquivos com soma, parado, topo da fila, vários de uma vez. Aviso de arquivos que já existem com a lista e a caixa "usar os arquivos que já estão aqui", desmarcada; recusa sem saída para arquivo maior e destino de outro torrent; erro de torrent recusado.
  - Painel de detalhe com o canal grande (`ProgressIndicator` com nome), arquivos com caixa de marcar e dados gerais, em cada um dos 8 estados, mais "aguardando escolha" (com "Escolher pasta e arquivos") e "sem pares" (com a dica de mover na fila ou pausar).
  - Remover com confirmação e a lista dos arquivos que ficam; Ajustes completos, gravados pelo motor.
  - Ponte completa: todos os `Pedido`, todo `Erro` de ação como aviso na barra inferior, soltar arquivos na janela, `.torrent` e magnet por argumento, Cmd/Ctrl+V, segunda instância com mensagem, fechamento limpo.
  - `--filme pasta`.
  - `scripts/evidencias.sh`: sobe o `demo`, abre o app em `--so-local`, gera os prints da janela real nos três tamanhos e dois temas, grava `demo.jsonl` com `correnteza baixar --json`, e encerra tudo.
  - Imagens olhadas e corrigidas contra o padrão de design do programa.
- **Prova:** `CARGO_BUILD_JOBS=2 python3 ../programa/bin/vez pesado 3 cargo test -p correnteza-tela -p correnteza-app --locked && python3 ../programa/bin/vez tela 1 scripts/evidencias.sh && test "$(ls docs/evidencias/design/janela-*.png | wc -l | tr -d " ")" -ge 18 && test -s docs/evidencias/demo.jsonl`
- **Critérios:** 3 e 4 (na tela), 5, 6 (na tela), 11 (janela), 12, 15, 16, 18, 19.

### T6. Provas de falha, segurança e carga

- **Papel:** tester. **Modelo:** sonnet. **Effort:** high. **Depende de:** T5.
- **Arquivos:** `crates/*/tests/**`, `docs/medicoes.md`; correção na causa em `crates/**` quando um teste achar defeito. Não edita `site/`, `.github/` nem os arquivos da raiz que são da T7.
- **Resultado:** testes que tentam quebrar o produto.
  - Entrada hostil: `.torrent` com cada forma de caminho perigoso (conferindo que nada nasce fora da pasta), `.torrent` de 33 MiB, bencode truncado, link simbólico para fora. Torrent com pasta `E.T.` e arquivo com `:` no nome baixa neste Mac.
  - Arquivo da pessoa: destino com arquivos alheios de mesmo nome, com maiúsculas trocadas e com pasta que é link simbólico; dois torrents com `README.txt`. Em todos, o SHA-256 do que não é do torrent não muda.
  - Tracker hostil contra o binário `correnteza`: resposta de 256 MiB, lixo e resposta que nunca termina, com o RSS do processo medido antes e durante (`ps -o rss= -p`). Passa se cresce menos de 64 MiB e o torrent conclui pelo tracker bom.
  - Estado: `correnteza.json` corrompido, `session.json` corrompido, cópia do `.torrent` apagada, pasta sem permissão.
  - Carga: 20 torrents com fila de 2; limite de 1 MiB/s medido em 10 s na descida e na subida; ratio depois de reabrir e depois de 20 pausas e retomadas; 10.000 linhas.
  - Higiene: teste que falha se algum teste montar rede fora de `Rede::so_local`; processos e portas depois da suíte.
  - Tentar `cargo check --workspace --tests --target x86_64-pc-windows-msvc` como aviso antecipado e registrar o resultado, sem tratar como prova de Windows.
  - Números e limites achados em `docs/medicoes.md`, com uma seção "Limites para o README" que a T8 copia.
- **Prova:** `CARGO_BUILD_JOBS=2 python3 ../programa/bin/vez pesado 3 cargo test --workspace --locked && test -z "$(pgrep -fl 'target/(debug|release)/(correnteza|examples/demo)')" && test -z "$(lsof -nP -iTCP:4250-4259 -sTCP:LISTEN)" && grep -q "Limites para o README" docs/medicoes.md`
- **Critérios:** 4 e 11 (arquivo alheio), 7, 8, 9, 13, 14, 17, 21.

### T7. Site, licença, comunidade, CI e README

- **Papel:** dev-front. **Modelo:** sonnet. **Effort:** high. **Depende de:** T5.
- **Arquivos:** `site/**`, `README.md`, `README.en.md`, `LICENSE`, `NOTICE`, `licencas-terceiros.md`, `deny.toml`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `.github/**`, `docs/primeiras-tarefas.md`, `scripts/licencas.py`, `scripts/site-prints.sh`, `docs/evidencias/design/site-*.png`. Não compila nem edita `crates/`.
- **Resultado:**
  - `site/` sem build. Primeira dobra: o canal de pedaços enchendo com os dados reais de `docs/evidencias/demo.jsonl` (JavaScript próprio e pequeno) ao lado da janela real (imagens da T5 em `site/midia/`, lugar do vídeo com imagem de capa). Título em Bricolage Grotesque, WOFF2 e licença em `site/fontes/`. Sem JavaScript e com `prefers-reduced-motion`, o canal aparece cheio e todo o texto continua legível. Link curto para os limites conhecidos, sem mostrar obra.
  - README em português: instalar, compilar, baixar o exemplo servido por `cargo run -p correnteza-motor --example demo` pela janela e pelo CLI, atalhos e a seção "Limites conhecidos": Windows e Linux não testados na janela, sem MSE, sem v2 puro, sem limite por torrent, conferência completa depois de queda, torrent sem pares segura a vaga da fila. Os limites medidos pela T6 entram na T8. Versão curta em inglês.
  - Apache-2.0; `NOTICE` citando a cópia alterada de `librqbit-tracker-comms` a partir de `terceiros/librqbit-tracker-comms/ALTERACOES.md`; `licencas-terceiros.md` gerado do `cargo metadata` com conferência de licença permitida.
  - Modelos de issue e PR, guia de contribuição, código de conduta, política de segurança, dez primeiras tarefas, entre elas enviar ao upstream o teto do tracker e a fila que pula torrent sem pares.
  - `ci.yml`: fmt, clippy, build e teste com `--locked` em macOS, Linux e Windows; artefatos dos três, com `correnteza.exe` e `correnteza-app.exe`; `cargo-deny`. `pages.yml` com `upload-pages-artifact` e `deploy-pages` em jobs separados.
- **Prova:** `ruby -ryaml -e 'Dir[".github/workflows/*.yml"].each { |f| YAML.load_file(f) }' && python3 scripts/licencas.py --confere && grep -q "librqbit-tracker-comms" NOTICE && python3 ../programa/bin/vez tela 1 scripts/site-prints.sh && test "$(ls docs/evidencias/design/site-*.png | wc -l | tr -d " ")" -ge 3 && ! git grep -nIE "/Users/[a-z]|/home/[a-z]"` (o script abre `site/index.html` no Chrome sem janela em 375, 768 e 1440 px e encerra o navegador pelo PID).
- **Critérios:** 1 (CI escrito; rodar depende de publicar), 22, 24 (sem o vídeo), 25.

### T8. QA no app real, com prints e vídeo

- **Papel:** qa. **Modelo:** sonnet. **Effort:** high. **Depende de:** T6, T7.
- **Arquivos:** `docs/validacao.md`, `site/midia/**`, `docs/evidencias/**`, `README.md`, `README.en.md`, `docs/primeiras-tarefas.md` (nesses três, só os limites conhecidos). Não conserta código: defeito vira linha "falhou" com o cenário.
- **Resultado:**
  - Primeiro passo, antes de validar: copiar a seção "Limites para o README" de `docs/medicoes.md` para "Limites conhecidos" do `README.md`, resumir no `README.en.md` e levar para `docs/primeiras-tarefas.md` o que for trabalho em aberto. Commit.
  - Clone local limpo em pasta temporária, seguindo só o README.
  - Cada um dos 25 critérios com comando, resultado e estado (passou, falhou, não testado) em `docs/validacao.md`.
  - Prints finais da janela real (`--print`) e vídeo de 30 a 60 s (`--filme` e `ffmpeg`) mostrando abrir um `.torrent`, escolher arquivos, o canal enchendo, pausar, a fila andar e a semeadura, só com o conteúdo de exemplo. Cada quadro revisto antes de entrar em `site/midia/`.
  - Página conferida nas três larguras com o vídeo no lugar.
  - VoiceOver: se der para ler a árvore da janela real sem mudar ajuste do Mac, registrar; senão "não testado, depende do dono".
  - Tempo de abrir a janela e velocidade em loopback medidos.
  - Conferência final de processos, portas e temporários.
- **Prova:** `test -s site/midia/demo.mp4 && test "$(ls site/midia/*.png | wc -l | tr -d " ")" -ge 4 && test "$(grep -cE '^\| *[0-9]+ *\|' docs/validacao.md)" -ge 25 && grep -q "Limites conhecidos" README.md && test -z "$(pgrep -fl 'target/(debug|release)/(correnteza|examples/demo)')" && ! git grep -nIE "/Users/[a-z]|/home/[a-z]"`
- **Critérios:** todos, com destaque para 23 e 24.

---

## Riscos

1. **Motor de terceiros.** A librqbit não tem MSE, v2 puro nem limite por torrent trocável; magnet sem pares não volta. Travada em `=9.1.0`, isolada em `motor/src/rqbit.rs`. O que ela faz de um jeito que perde dado (soltar arquivos na pasta, sobrescrever, apagar tudo, zerar o contador de enviado, apagar o `.torrent`, não sincronizar os dados) é coberto por código nosso e por teste que confere conteúdo.
2. **Cópia local de `librqbit-tracker-comms`.** Dez linhas nossas numa crate de terceiros: a cada versão nova da librqbit a cópia é refeita. Some quando o upstream aceitar a correção, e enviar depende do dono.
3. **Dois estados em disco** (o da librqbit e o nosso), mais a nossa cópia dos `.torrent`. A reconciliação ao abrir é o ponto onde se perde ou duplica torrent: T2 testa fechar, reabrir e a queda entre esquecer e adicionar, T4 testa `kill -9`, T6 corrompe cada arquivo.
4. **Conferência completa depois de queda.** Protege o arquivo, mas custa minutos em torrent grande a cada `kill -9` ou falta de energia. Está declarada no README.
5. **Fila por pausar e retomar.** Pausar derruba conexões e zera o contador do motor; ciclos seguidos podem atrasar. A fila só age quando a decisão muda, e o enviado é lido antes de cada pausa. Torrent sem pares segura a vaga: limite declarado.
6. **Interface.** A lista é própria e a marca de seleção para leitor de tela é manual. VoiceOver real não foi ouvido. A janela no Windows e no Linux não é aberta por ninguém nesta rodada.
7. **Tempo em teste.** Limite, fila, prazo de 30 s do tracker e medição de memória dependem de relógio e da máquina: as medições usam janela de 10 s e margem de 20%, e o teste do tracker que nunca termina leva pelo menos 30 s.
8. **Portas fixas.** Dez portas para tudo; os testes com rede são seriais e a suíte fica mais lenta.
9. **Árvore de trabalho compartilhada.** Duas tarefas ao mesmo tempo no mesmo diretório: os limites de arquivos acima existem para um build pela metade não quebrar o outro.
10. **Windows.** Regras de nome de arquivo (testadas aqui por parâmetro) e trava de instância só são provadas no sistema real pelo CI, que só roda depois de publicar.
11. **Motor carregado.** T2 e T9 são as tarefas mais pesadas e ficam em sequência no mesmo crate; atraso nelas atrasa T4 e T5. A T3 segue em paralelo.

## Depende do dono

- Publicar no GitHub e no Pages: só então o CI roda e prova macOS, Linux e Windows. Feito em 26/12/2026: [51937408953](https://github.com/edsuuu/seedpace/actions/runs/51937408953).
- Primeiro download em rede pública (DHT e tracker reais).
- Ouvir a janela com o VoiceOver (ligar muda ajuste do macOS) e abrir a janela em Windows e Linux.
- Assinatura e notarização para macOS e Windows.
- Enviar ao upstream da librqbit a correção do teto do tracker: o diff fica pronto em `terceiros/librqbit-tracker-comms/ALTERACOES.md`.
