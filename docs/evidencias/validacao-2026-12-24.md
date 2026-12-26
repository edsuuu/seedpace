# Validação da v1, passagem de 24/12/2026

> Registro guardado como foi escrito, com os nomes da época (a tabela de nomes antigos e novos está no alto de [plano.md](../plano.md)). A passagem que vale hoje é [validacao.md](../validacao.md). O D5, aberto aqui, foi corrigido no mesmo dia.

QA, 24/12/2026, terceira passagem. Máquina: Apple M2 (8 núcleos, 24 GB), macOS 27.2.1, rustc 1.97.1. Clone local limpo do commit `d35015c` em pasta temporária, seguindo o README. Tudo abaixo foi executado nesta passagem, salvo onde está dito. A rede foi só `127.0.0.1`, com conteúdo gerado na hora.

**Resultado dos 25 critérios: 23 passaram, nenhum falhou, 2 não testados por inteiro (1 e 12).** Dos pedidos do dono fora dos critérios, a página passou, a janela no `appassert` não foi testada e a regra "código em inglês, uma linguagem por projeto" não é cumprida. Há um defeito novo, pequeno e aberto (D5).

A tela do Mac estava bloqueada. Nenhuma tecla real chegou à janela e a árvore de acessibilidade da janela real não foi lida. A janela, compilada com `--release`, foi operada pelo próprio `--roteiro`, que injeta as teclas por dentro do app, e fotografada por ela mesma.

## Comandos de base, no clone limpo

| Comando | Resultado |
| --- | --- |
| `cargo build --release --locked` | saída 0, 8 min 33 s |
| `cargo build --workspace --locked` | saída 0, 3 min 16 s |
| `cargo test --workspace --locked --no-fail-fast` | saída 0, 230 passaram, 0 falharam, 3 ignorados, 7 min 17 s |
| `cargo test -p correnteza-motor --locked --test carga -- --ignored --nocapture --test-threads=1` | saída 0, 3 passaram (os 3 ignorados da linha de cima) |
| `cargo test -p correnteza-cli --locked --test hostil -- --nocapture --test-threads=1` | saída 0, 2 passaram |
| `cargo test -p correnteza-tela --release --locked --test lista dez_mil -- --nocapture` | saída 0 |
| `cd qa && npm ci && npx playwright test` | saída 0, 87 passaram (Chromium, Firefox e WebKit), 1,7 min |
| `cargo fmt --check` e `cargo clippy --workspace --locked -- -D warnings` | saída 0 |
| `python3 scripts/licencas.py --confere` | 646 dependências, todas com licença permitida |
| `scripts/evidencias.sh` e `scripts/site-prints.sh` | não rodados nesta passagem |

Os tempos são com outras equipes usando a máquina e `CARGO_BUILD_JOBS=2`.

## Critérios

| Nº | Critério | Estado | Evidência |
| --- | --- | --- | --- |
| 1 | Compila e testa | não testado | macOS ARM64: compilação e 230 testes passaram. O CI está escrito para os três sistemas e nunca rodou, então não há prova de Linux, de Windows nem dos `.exe`. |
| 2 | Baixar por `.torrent` | passou | `correnteza baixar` dos três exemplos: saída 0 e SHA-256 de todos os arquivos igual ao da origem (4,6 s, 8,6 s e 16,6 s). |
| 3 | Magnet | passou | CLI, com o semeador desligado: "buscando metadados" e nada escrito; `kill -9` e `rodar` mantém; `--pasta` e `--so 0,1` valeram quando o semeador subiu; `remover` durante a busca não deixa arquivo. Janela: Esc no diálogo cancela e a lista fica vazia; fechada durante a busca e reaberta, mostra "aguardando escolha" (conta em "Parados") com o botão "Escolher pasta e arquivos" e nada escrito; magnet com o semeador no ar baixou igual. O botão "Escolher pasta e arquivos" foi visto, não apertado; a suíte cobre o passo. |
| 4 | Pasta e arquivos | passou | `arquivos` lista sem criar nada e o diálogo mostra "Vai para". 2 de 3: total 8.391.608 B, os dois iguais, o terceiro com 64 KiB em disco. Arquivo alheio sem confirmação, arquivo maior com `--usar-existentes` e destino de outro torrent: saída 1 e conteúdo intacto. Marcar o terceiro depois: pela suíte. Ver O4. |
| 5 | Lista | passou | As oito colunas aparecem na janela. Com `--json`, 33 retratos: intervalo médio de 0,51 s e maior de 0,98 s. O atraso entre o motor e o pixel não foi medido à parte. |
| 6 | Estados | passou | Suíte: `detalhe_em_cada_estado`, `cada_estado_diz_o_que_acontece_e_oferece_o_que_da_para_fazer`, `pausar_durante_a_conferencia_mostra_parado_e_retomar_volta_a_verificar`. Na janela real: baixando, semeando, parado, concluído, buscando metadados e aguardando escolha. Na linha de comando: verificando, na fila e com erro. |
| 7 | Fila | passou | Suíte: `fila_respeita_o_maximo_a_ordem_e_a_pausa_da_pessoa`. Carga: 20 torrents com fila de 2, pico de 2, todos concluíram. CLI: pausado continuou parado depois de `rodar`. |
| 8 | Limites | passou | Binário `--release`, 10 s com limite de 1 MiB/s: descida 1023,2 KiB/s, subida 1023,6 KiB/s (teto 1228,8). Ao vivo, pelos ajustes da janela: 3,0 MiB/s, 498,1 KiB/s com limite de 500K e de volta a 3,0 MiB/s sem reiniciar. |
| 9 | Semeadura | passou | Outro cliente local baixou o arquivo inteiro do nosso, com SHA-256 igual. Com `--ate-ratio 1.0` parou em 20.971.520 B enviados (ratio 1,000), saiu com 0 e continuou "concluído", com o mesmo enviado, 7 s depois de reabrir. Pausar e retomar duas vezes não diminuiu o enviado; na carga, 20 vezes também não. |
| 10 | Retomada | passou | `kill -9` no meio e 1 MiB zerado: "verificando", "baixando" de 45%, concluiu e o SHA-256 confere. Fechamento normal: reabriu em 0,5 s mesmo com 1 MiB zerado, ou seja, sem conferir tudo; `verificar` achou o estrago e o arquivo voltou a ser igual. |
| 11 | Ações | passou | CLI: pausar no meio, retomar e concluir; id inexistente sai com 1; apagar poupa `notas.txt` e os não escolhidos; arquivo que não deu para apagar é listado, com saída 1. Pasta sumida: "com erro", e volta com `retomar`. Janela, pelo teclado: pausar, retomar, remover sem apagar (arquivos ficam) e remover apagando (somem). |
| 12 | Importar | não testado | Por argumento passou, no CLI e na janela: três mais um repetido dão três linhas. O diálogo do sistema e o arrastar de verdade não foram usados; o arrastar só tem teste simulado (`soltar_na_janela_abre_os_torrents_e_diz_o_que_ficou_de_fora`). |
| 13 | Caminho seguro | passou | `..`, `.`, nome vazio de caminho absoluto, barra no nome, nome do torrent com `../`, quebra de linha, NUL e link simbólico para fora: saída 1 e nada criado fora. `E.T.` com `cap: 1.txt` baixou igual. Regras do Windows só por parâmetro, nos testes do `nucleo`. |
| 14 | Leitura limitada | passou | `.torrent` de 33 MiB: saída 1, com pico de 10,5 MiB de memória. Teste `hostil`: resposta gigante, lixo e sem fim levam o RSS de 22.336 a 27.488 KiB; enxurrada de endereços, de 22.224 a 31.952 KiB. O teto é crescer menos de 64 MiB, e o torrent concluiu pelo tracker bom. |
| 15 | Teclado | passou | Janela real com teclas injetadas pelo app: adicionar, colar magnet, pausar, retomar, filtrar, trocar limite nos ajustes, remover e Esc, sempre com o foco à vista. No diálogo de remover com 9 arquivos, Tab chega à lista e End mostra os últimos (era o D1). Cmd+O abre o diálogo do sistema, que não foi testado. |
| 16 | Leitor de tela | passou | Suíte: `nenhum_controle_fica_sem_nome_e_a_lista_diz_o_total` e `linha_diz_nome_estado_progresso_velocidade_e_tempo`. VoiceOver: não testado. Árvore da janela real: não testada (tela bloqueada). |
| 17 | Lista longa | passou | `--release`, 10.000 linhas: 0,21 ms por quadro, 0,33 ms com tudo selecionado, 0,67 ms com retrato novo. Teclas: `setas_home_end_e_paginas_andam_e_mantem_a_linha_a_vista`. |
| 18 | Tema | passou | `texto_passa_de_4_5_e_controle_foco_e_agua_passam_de_3`. Janela real fotografada em 960x600, 1024x640, 1280x800, 1440x900 e 1600x1000 nos dois temas, e olhada em 960, 1024, 1440 e 1600: sem corte, sobreposição nem rolagem horizontal. |
| 19 | Telas completas | passou | `docs/evidencias/design/lista-*`: vazio, buscando, erro, concluído, nome longo e muitos dados, nos dois temas; seis delas olhadas. São desenhadas pelo teste, com dados inventados, e o teste `imagens` da suíte compara com elas. |
| 20 | Uma instância | passou | Segundo CLI e segunda janela (em roteiro) saem com 3 e "já está aberto"; no CLI, `correnteza.json` ficou igual. O aviso em diálogo do sistema não foi visto. |
| 21 | Limpeza | passou | Depois dos roteiros de QA e da suíte, `pgrep` e `lsof` voltaram vazios. |
| 22 | Sem dados pessoais | passou | `git grep -nIE "/Users/[a-z]\|/home/[a-z]"` não acha nada. Prints e vídeo só têm nomes de exemplo e `~/Downloads`. |
| 23 | README | passou | Clone local, compilar, `cargo run ... --example demo`, baixar pelo CLI (`.torrent` e magnet) e pela janela: SHA-256 igual. Na janela, o Enter veio do `--roteiro` e a pasta pessoal era temporária. O `git clone` do README ainda falha: o endereço no GitHub responde 404. |
| 24 | Página | passou | 87 casos do Playwright. Olhada em 375, 768 e 1440 px: o canal e o vídeo estão na primeira dobra, e o vídeo tocou nas três larguras (1280 px, 53,9 s). |
| 25 | Repositório | passou | `LICENSE` Apache-2.0, `NOTICE`, `licencas-terceiros.md`, guia, conduta, segurança, modelos de issue e PR, `ci.yml`, `pages.yml` e `docs/primeiras-tarefas.md`. Nenhum link relativo quebrado nos `.md` e `.html`. |

## Pedidos do dono fora dos 25 critérios

De `programa/OBJETIVO.md`, que vale mais que o plano.

| Pedido | Estado | Evidência |
| --- | --- | --- |
| Página testada no Playwright em Chromium, Firefox e WebKit, a 320, 375, 768, 1024, 1440 e 1920 px, com o teste no repositório e no CI | passou aqui; o CI nunca rodou | `qa/pagina.spec.mjs`: 87 casos, nos dois temas, com e sem movimento reduzido. |
| Janela testada com o `appassert`, com escala de 100, 125 e 150% | não testado | Não há teste no repositório. Duas tentativas pararam em `app_unresponsive: a tela do Mac está bloqueada`. O `doctor` diz que a Acessibilidade está liberada e a Gravação de Tela não. |
| Código em inglês e uma linguagem por projeto (regra de 23/12/2026) | não cumprido | Pastas, arquivos, tipos, comandos e opções estão em português (`crates/nucleo`, `baixar`, `--pasta`). Há ferramenta em Python (`scripts/licencas.py`) e em Node (dentro de `scripts/site-prints.sh`). A regra diz que projeto pronto entra nela quando for mexido. |

## Defeito aberto

### D5. `baixar <magnet> --parado` não sai enquanto não há pares

1. Com nenhum semeador no ar, rodar `correnteza --estado PASTA --so-local 4252 baixar "magnet:?xt=urn:btih:abababababababababababababababababababab&dn=nada&tr=http://127.0.0.1:4259/announce" --parado --pasta DESTINO`.

Esperado: sair logo, como dizem a ajuda ("Adiciona parado e sai") e `docs/cli.md` ("adiciona sem baixar e sai"). Obtido: em 90 s não saiu; foi encerrado à força. O magnet ficou guardado e nada se perdeu. Com `.torrent`, o mesmo comando sai em 1,1 s. Corrigir o comando ou a documentação.

## Defeitos achados e corrigidos

Ficam aqui os passos que os mostravam. As decisões estão em `docs/decisoes.md`. O QA repetiu os cinco nesta passagem e nenhum voltou: D0 com um tracker em `192.0.2.1` e outro em `localhost`, 12 s olhando os sockets do processo, só `127.0.0.1` apareceu; D1 na janela real; D2 pela suíte, e na janela real só nos diálogos; D3 e D4 pelo Playwright.

### D0. `--so-local` falava com a internet

1. Abrir com `--so-local` um `.torrent` com um tracker fora de `127.0.0.1`.

Esperado: nada sai do computador, como dizem o README e a ajuda. Obtido: o tracker era chamado e pares de qualquer endereço eram aceitos.

**Corrigido.** Testes: `tracker_fora_de_127_0_0_1_nao_e_chamado` (falhava antes) e `so_local_descarta_par_de_fora_venha_do_tracker_ou_de_outro_par`.

### D1. Lista do diálogo de remover não rola pelo teclado (critério 15)

1. Criar um torrent de uma pasta com 9 arquivos e adicionar com `--usar-existentes --parado`.
2. Abrir a janela, selecionar, `Delete`, marcar "Apagar também os arquivos".
3. Tentar ler a lista com Tab, setas, PageDown e End.

Esperado: chegar aos 9 nomes. Obtido: ficam sempre os mesmos 4; o foco só passa pela caixa e pelos dois botões.

**Corrigido.** Quatro testes em `crates/tela/tests/dialogos.rs`, um por lista.

### D2. Foco anda da direita para a esquerda nos grupos alinhados à direita

1. Abrir a janela com um torrent na lista e selecioná-lo.
2. Apertar Tab várias vezes.

Esperado: ordem de leitura. Obtido: engrenagem antes do filtro; no detalhe, "Abrir pasta" antes de "Verificar de novo"; nos diálogos, "Adicionar" antes de "Cancelar". Os ajustes abrem com o foco em "Escolher...", não em "Pasta padrão".

**Corrigido.** Teste: `tab_segue_a_ordem_de_leitura_nos_grupos_a_direita`.

### D3. A página não mostra o vídeo (critério 24)

1. Abrir `site/index.html`.

Esperado: vídeo do app real na página. Obtido: só o canal e as imagens; não há `<video>` no HTML. O arquivo está pronto em `site/midia/demo.mp4`.

**Corrigido.** Conferido por `scripts/site-prints.sh` e por `qa/pagina.spec.mjs`.

### D4. Falta o teste da página nos três navegadores

1. Procurar `playwright` no repositório e em `.github/workflows/`.

Esperado: teste da página no repositório, rodando no CI. Obtido: nenhum. Ao escrevê-lo, os links do rodapé vão reprovar pela altura. No macOS, o Firefox do Playwright só abriu com `CFFIXED_USER_HOME` apontando para uma pasta temporária.

**Corrigido** em `qa/`, com os links do rodapé em 24 px ou mais.

## Observações

- **O1.** `--ate-ratio 1.0` pode passar um pouco do alvo, porque o ratio é conferido a cada volta do laço: 1,000 nesta passagem, com subida de 1 MiB/s; 1,038 na segunda; 1,67 na primeira, sem limite de subida.
- **O2.** Com vaga livre, o torrent novo aparece por um instante como "na fila" antes de "baixando".
- **O3.** `correnteza criar` guarda os arquivos na ordem do disco, sem ordenar. `arquivos`, os índices de `--so` e o diálogo de remover seguem essa ordem.
- **O4.** "Destino de outro torrent" é conferido por arquivo, como diz a arquitetura. Dois torrents com o mesmo nome de pasta e arquivos diferentes dividem a pasta (visto na segunda passagem).
- **O5.** Nos ajustes, Enter dentro de um campo não salva; é preciso chegar a "Salvar" (visto na segunda passagem).

## Prints e vídeo

- `site/midia/janela-*.png`: seis imagens da janela real. Cinco aparecem na página; `janela-lista-escuro-960x600.png` não é usada nem na página nem no README.
- `site/midia/demo.mp4`: 54 s, 1280x800, H.264, gravado do app real na primeira passagem com `--filme`. Revisto agora em folha de contato: escolher arquivos, canal enchendo, pausar, fila andando e semeando. Está na primeira dobra da página.
- Nada foi regravado nesta passagem: as mídias existem, são do produto e as da página continuam iguais à tela de hoje. `docs/evidencias/design/janela-ajustes-*.png` é da primeira passagem, de antes de o foco inicial mudar para "Pasta padrão".
