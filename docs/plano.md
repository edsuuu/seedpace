# Correnteza: plano

Oito tarefas. Ler antes `docs/objetivo.md`, `docs/arquitetura.md` e `docs/prototipos/README.md` (as armadilhas do motor e do egui estão lá).

## Regras para todas

- Comandos a partir da raiz do projeto. `VEZ="python3 ../programa/bin/vez"`. Compilação e suíte: `CARGO_BUILD_JOBS=2 $VEZ pesado 3 <comando>`. Janela, navegador sem janela e captura: `$VEZ tela 1 <comando>`.
- Rede só em `127.0.0.1`, portas 4250 a 4259: tracker de teste em 4250, semeador em 4251, clientes de 4252 em diante. Os testes que usam porta rodam um de cada vez (trava única em `tests/apoio`). DHT, LSD e UPnP desligados em teste e na demonstração.
- Temporário só em `mktemp -d /private/tmp/correnteza-XXXXXX`, apagado no fim por `trap`. Processo aberto por script ou teste é encerrado pelo PID, também quando falha.
- Sempre `--locked`. Dependência nova só com motivo em `docs/decisoes.md`. `Cargo.toml` e `Cargo.lock` só são editados por quem o plano autoriza.
- Nenhum caminho pessoal em arquivo, saída gravada, print ou commit. Nomes de conteúdo inventados e neutros (`fotos-da-serra`, `disco-ao-vivo-flac`, `distribuicao-exemplo.iso`), nunca marca ou obra de terceiros.
- Cada tarefa termina com `cargo fmt --check` e `cargo clippy --locked -- -D warnings` limpos nas crates que tocou e com commits pequenos só dos próprios arquivos.
- Só se declara que funciona o que foi executado. O resto vai como "não testado" em `docs/decisoes.md`.

## Ordem e paralelismo

```
T1 ─┬─ T2 ── T4 ─┐
    └─ T3 ───────┴─ T5 ─┬─ T6 ─┐
                        └─ T7 ─┴─ T8
```

Em paralelo rodam T2 com T3, T3 com T4 e T6 com T7. Nenhum par edita os mesmos arquivos: T2 e T4 ficam em `crates/motor` e `crates/cli`; T3 fica em `crates/tela` e `assets`, que só dependem do `nucleo`; T7 não compila nem edita `crates/`.

---

### T1. Fio de ponta a ponta: um torrent local baixado aparece no CLI e na janela

- **Papel:** dev-back. **Modelo:** opus. **Effort:** high. **Depende de:** nada.
- **Arquivos:** `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `.gitignore`, `crates/nucleo/**`, `crates/motor/**`, `crates/cli/**`, `crates/tela/**`, `crates/app/**`, `scripts/fumaca.sh`, `docs/decisoes.md`.
- **Resultado:**
  - Workspace com as cinco crates e todas as dependências da arquitetura travadas com `=`. Depois desta tarefa, `Cargo.toml` e `Cargo.lock` só mudam na T2, T4, T5 e T6.
  - `nucleo` inteiro, com teste de unidade: contrato, `estado` (a tabela da arquitetura, linha por linha), `fila` (máximo, ordem, pausado pela pessoa, meta de ratio), `caminho` (cada recusa da seção Segurança) e `formato`.
  - `motor` mínimo: `abrir` com `Rede::so_local`, `previa` e `adicionar` de `.torrent`, laço que publica o `Retrato`, `fechar`. `tests/apoio`: tracker HTTP, gerador de arquivos e trava das portas.
  - `correnteza criar` e `correnteza baixar`.
  - `tela`: `Tela::desenhar` com uma lista simples que mostra nome, estado, progresso, velocidade e tempo de um `Retrato`, e um teste com `egui_kittest`.
  - `app`: janela real com a ponte, `--estado`, `--so-local`, `--fumaca` (60 quadros e sai com 0) e `--print`.
  - Teste do fio: gera arquivos, cria o `.torrent`, semeia, baixa pelo binário do CLI e compara o SHA-256.
- **Prova:** `CARGO_BUILD_JOBS=2 $VEZ pesado 3 sh -c 'cargo build --workspace --locked && cargo test --workspace --locked' && $VEZ tela 1 scripts/fumaca.sh` (o script semeia um torrent local, abre a janela com `--fumaca`, confere o código 0 e um PNG não vazio de `--print`, e fecha tudo).
- **Critérios:** 1 (parte local), 2, 22.

### T2. Motor completo: magnet, escolha de arquivos, fila, ratio, limites e retomada

- **Papel:** dev-back. **Modelo:** opus. **Effort:** high. **Depende de:** T1.
- **Arquivos:** `crates/motor/**`; `Cargo.toml` e `Cargo.lock` só se faltar dependência. Em `crates/nucleo`, só correção com teste, sem mudar o contrato.
- **Resultado:** todos os métodos de `Motor`.
  - Magnet com busca cancelável, mostrado como "buscando metadados" e guardado entre sessões.
  - `escolher_arquivos`, `verificar` (esquecer e adicionar de novo), `remover` com e sem arquivos, `mover_na_fila`, `configurar` com limites trocados ao vivo.
  - Laço aplicando `nucleo::fila`; enviado acumulado e meta de ratio.
  - `guarda`: `correnteza.json` com gravação atômica, `.bak`, trava de instância, pasta 0700; reconciliação com a sessão da librqbit ao abrir.
  - `detalhe` com o mapa de pedaços e `canal` de 48 células no `Resumo`.
  - Pasta sem permissão leva a "com erro", sem derrubar os outros.
  - `examples/demo`: tracker e semeador locais com conteúdo de exemplo e subida limitada, que imprime os `.torrent` e os magnets e fecha limpo com Ctrl-C.
  - Testes de integração em loopback para cada item, incluindo fechar e reabrir no meio do download.
- **Prova:** `CARGO_BUILD_JOBS=2 $VEZ pesado 3 cargo test -p correnteza-nucleo -p correnteza-motor --locked`
- **Critérios:** 3, 4, 6, 7, 8, 9, 10 (fechamento normal), 20.

### T3. Interface: sistema visual, lista viva e teclado

- **Papel:** dev-front. **Modelo:** opus. **Effort:** high. **Depende de:** T1.
- **Arquivos:** `crates/tela/**`, `assets/**`, `docs/evidencias/design/**`. Não edita `nucleo`, `motor`, `app`, `Cargo.toml` nem `Cargo.lock`.
- **Resultado:**
  - Tokens dos dois temas com teste de contraste; Bricolage Grotesque, Instrument Sans e JetBrains Mono embutidas com tag, SHA-256 e licença; ícones Phosphor.
  - Componentes: botão, campo, caixa de marcar, aba, dica e aviso, todos com nome acessível e foco visível.
  - Lista própria: cabeçalho que ordena, canal de pedaços de 48 células em cada linha, seleção múltipla, todos os atalhos da arquitetura, nó `Role::Row` com nome composto e `set_selected`.
  - Lateral de estados com contagem, barra de ações, barra inferior, tela vazia, filtro sem resultado, nome longo, 10.000 itens.
  - "Reduzir movimento" respeitado.
  - Testes com `egui_kittest`: árvore de acessibilidade sem controle sem nome, teclado, custo do quadro com 10.000 itens.
  - Imagens geradas pelo teste em 960x600, 1280x800 e 1600x1000, nos dois temas, olhadas e corrigidas.
- **Prova:** `CARGO_BUILD_JOBS=2 $VEZ pesado 3 cargo test -p correnteza-tela --locked && test "$(ls docs/evidencias/design/lista-*.png | wc -l | tr -d " ")" -ge 12`
- **Critérios:** 15 e 16 (lista), 17, 18, 19 (vazio, nome longo, muitos dados).

### T4. CLI completa e prova de queda do processo

- **Papel:** dev-back. **Modelo:** sonnet. **Effort:** medium. **Depende de:** T2.
- **Arquivos:** `crates/cli/**`, `docs/cli.md`. Pode corrigir `crates/motor` com teste junto.
- **Resultado:** todos os comandos da tabela da arquitetura, `--json` (uma linha por retrato, com o `Resumo` inteiro), `--estado`, `--so-local`, códigos de saída 0, 1, 2 e 3, progresso legível no terminal. Testes que rodam o binário: `.torrent` e magnet com SHA-256 conferido, `--so`, `kill -9` no meio seguido de `rodar` até concluir, segunda instância com código 3, `remover --apagar-arquivos` sem tocar em nada fora da pasta, `lista` sem abrir o motor.
- **Prova:** `CARGO_BUILD_JOBS=2 $VEZ pesado 3 cargo test -p correnteza-cli --locked`
- **Critérios:** 2, 3, 4, 10 (`kill -9`), 11 (CLI), 20.

### T5. Interface ligada ao motor: adicionar, detalhe, remover e ajustes

- **Papel:** dev-front. **Modelo:** sonnet. **Effort:** high. **Depende de:** T3, T4.
- **Arquivos:** `crates/tela/**`, `crates/app/**`, `scripts/evidencias.sh`, `docs/evidencias/design/**`, `docs/evidencias/demo.jsonl`. Pode corrigir `crates/motor` com teste junto.
- **Resultado:**
  - Diálogo Adicionar: prévia, pasta por campo e por `rfd`, árvore de arquivos com soma, parado, topo da fila, erro de torrent recusado, vários de uma vez.
  - Painel de detalhe com o canal grande (`ProgressIndicator` com nome), arquivos com caixa de marcar e dados gerais, em cada um dos 8 estados.
  - Remover com confirmação; Ajustes completos, gravados pelo motor.
  - Ponte completa: todos os `Pedido`, avisos de erro, soltar arquivos na janela, `.torrent` e magnet por argumento, Cmd/Ctrl+V, segunda instância com mensagem, fechamento limpo.
  - `--filme pasta`.
  - `scripts/evidencias.sh`: sobe o `demo`, abre o app em `--so-local`, gera os prints da janela real nos três tamanhos e dois temas, grava `demo.jsonl` com `correnteza baixar --json`, e encerra tudo.
  - Imagens olhadas e corrigidas contra o padrão de design do programa.
- **Prova:** `CARGO_BUILD_JOBS=2 $VEZ pesado 3 cargo test -p correnteza-tela -p correnteza-app --locked && $VEZ tela 1 scripts/evidencias.sh && test "$(ls docs/evidencias/design/janela-*.png | wc -l | tr -d " ")" -ge 18 && test -s docs/evidencias/demo.jsonl`
- **Critérios:** 5, 6 (na tela), 11 (janela), 12, 15, 16, 18, 19.

### T6. Provas de falha, segurança e carga

- **Papel:** tester. **Modelo:** sonnet. **Effort:** high. **Depende de:** T5.
- **Arquivos:** `crates/*/tests/**`, `docs/medicoes.md`; correção na causa em `crates/**` quando um teste achar defeito. Não edita `site/`, `.github/` nem os arquivos da raiz que são da T7.
- **Resultado:** testes que tentam quebrar o produto.
  - Entrada hostil: `.torrent` com cada forma de caminho perigoso (conferindo que nada nasce fora da pasta), `.torrent` de 33 MiB, bencode truncado, link simbólico para fora.
  - Tracker hostil: resposta de 256 MiB, lixo, e resposta que nunca termina, com a memória do processo medida.
  - Estado: `correnteza.json` corrompido e `session.json` corrompido; pasta sem permissão.
  - Carga: 20 torrents com fila de 2; limite de 1 MiB/s medido em 10 s na descida e na subida; ratio depois de reabrir; 10.000 linhas.
  - Higiene: teste que falha se algum teste montar rede fora de `Rede::so_local`; processos e portas depois da suíte.
  - Tentar `cargo check --workspace --tests --target x86_64-pc-windows-msvc` como aviso antecipado e registrar o resultado, sem tratar como prova de Windows.
  - Números e limites achados em `docs/medicoes.md`.
- **Prova:** `CARGO_BUILD_JOBS=2 $VEZ pesado 3 cargo test --workspace --locked && test -z "$(pgrep -fl 'target/(debug|release)/(correnteza|examples/demo)')" && test -z "$(lsof -nP -iTCP:4250-4259 -sTCP:LISTEN)"`
- **Critérios:** 7, 8, 9, 13, 14, 17, 21.

### T7. Site, licença, comunidade, CI e README

- **Papel:** dev-front. **Modelo:** sonnet. **Effort:** high. **Depende de:** T5.
- **Arquivos:** `site/**`, `README.md`, `README.en.md`, `LICENSE`, `NOTICE`, `licencas-terceiros.md`, `deny.toml`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `.github/**`, `docs/primeiras-tarefas.md`, `scripts/licencas.py`, `scripts/site-prints.sh`, `docs/evidencias/design/site-*.png`. Não compila nem edita `crates/`.
- **Resultado:**
  - `site/` sem build. Primeira dobra: o canal de pedaços enchendo com os dados reais de `docs/evidencias/demo.jsonl` (JavaScript próprio e pequeno) ao lado da janela real (imagens da T5 em `site/midia/`, lugar do vídeo com imagem de capa). Título em Bricolage Grotesque, WOFF2 e licença em `site/fontes/`. Sem JavaScript e com `prefers-reduced-motion`, o canal aparece cheio e todo o texto continua legível. Link curto para os limites conhecidos, sem mostrar obra.
  - README em português: instalar, compilar, baixar o exemplo servido por `cargo run -p correnteza-motor --example demo` pela janela e pelo CLI, atalhos, limites conhecidos (Windows e Linux não testados na janela, sem MSE, sem v2 puro, sem limite por torrent, o que a T6 medir). Versão curta em inglês.
  - Apache-2.0, `NOTICE`, `licencas-terceiros.md` gerado do `cargo metadata` com conferência de licença permitida.
  - Modelos de issue e PR, guia de contribuição, código de conduta, política de segurança, dez primeiras tarefas.
  - `ci.yml`: fmt, clippy, build e teste com `--locked` em macOS, Linux e Windows; artefatos dos três, com `correnteza.exe` e `correnteza-app.exe`; `cargo-deny`. `pages.yml` com `upload-pages-artifact` e `deploy-pages` em jobs separados.
- **Prova:** `ruby -ryaml -e 'Dir[".github/workflows/*.yml"].each { |f| YAML.load_file(f) }' && python3 scripts/licencas.py --confere && $VEZ tela 1 scripts/site-prints.sh && test "$(ls docs/evidencias/design/site-*.png | wc -l | tr -d " ")" -ge 3 && ! git grep -nIE "/Users/[a-z]|/home/[a-z]"` (o script abre `site/index.html` no Chrome sem janela em 375, 768 e 1440 px e encerra o navegador pelo PID).
- **Critérios:** 1 (CI escrito; rodar depende de publicar), 22, 24 (sem o vídeo), 25.

### T8. QA no app real, com prints e vídeo

- **Papel:** qa. **Modelo:** sonnet. **Effort:** high. **Depende de:** T6, T7.
- **Arquivos:** `docs/validacao.md`, `site/midia/**`, `docs/evidencias/**`. Não conserta código: defeito vira linha "falhou" com o cenário.
- **Resultado:**
  - Clone local limpo em pasta temporária, seguindo só o README.
  - Cada um dos 25 critérios com comando, resultado e estado (passou, falhou, não testado) em `docs/validacao.md`.
  - Prints finais da janela real (`--print`) e vídeo de 30 a 60 s (`--filme` e `ffmpeg`) mostrando abrir um `.torrent`, escolher arquivos, o canal enchendo, pausar, a fila andar e a semeadura, só com o conteúdo de exemplo. Cada quadro revisto antes de entrar em `site/midia/`.
  - Página conferida nas três larguras com o vídeo no lugar.
  - VoiceOver: se der para ler a árvore da janela real sem mudar ajuste do Mac, registrar; senão "não testado, depende do dono".
  - Tempo de abrir a janela e velocidade em loopback medidos.
  - Conferência final de processos, portas e temporários.
- **Prova:** `test -s site/midia/demo.mp4 && test "$(ls site/midia/*.png | wc -l | tr -d " ")" -ge 4 && test "$(grep -cE '^\| *[0-9]+ *\|' docs/validacao.md)" -ge 25 && test -z "$(pgrep -fl 'target/(debug|release)/(correnteza|examples/demo)')" && ! git grep -nIE "/Users/[a-z]|/home/[a-z]"`
- **Critérios:** todos, com destaque para 23 e 24.

---

## Riscos

1. **Motor de terceiros.** A librqbit não tem MSE, v2 puro, limite por torrent trocável nem teto na resposta do tracker HTTP; magnet sem pares não volta. Travada em `=9.1.0`, isolada em `motor/src/rqbit.rs`.
2. **Dois estados em disco** (o da librqbit e o nosso). A reconciliação ao abrir é o ponto onde se perde ou duplica torrent: T2 testa fechar e reabrir, T4 testa `kill -9`, T6 corrompe cada arquivo.
3. **Fila por pausar e retomar.** Pausar derruba conexões; ciclos seguidos podem atrasar. A fila só age quando a decisão muda.
4. **Interface.** A lista é própria e a marca de seleção para leitor de tela é manual. VoiceOver real não foi ouvido. A janela no Windows e no Linux não é aberta por ninguém nesta rodada.
5. **Tempo em teste.** Limite e fila dependem de relógio: as medições usam janela de 10 s e margem de 20%.
6. **Portas fixas.** Dez portas para tudo; os testes com rede são seriais e a suíte fica mais lenta.
7. **Árvore de trabalho compartilhada.** Duas tarefas ao mesmo tempo no mesmo diretório: os limites de arquivos acima existem para um build pela metade não quebrar o outro.
8. **Windows.** Regras de nome de arquivo e trava de instância só são provadas pelo CI, que só roda depois de publicar.

## Depende do dono

- Publicar no GitHub e no Pages: só então o CI roda e prova macOS, Linux e Windows.
- Primeiro download em rede pública (DHT e tracker reais).
- Ouvir a janela com o VoiceOver (ligar muda ajuste do macOS) e abrir a janela em Windows e Linux.
- Assinatura e notarização para macOS e Windows.
