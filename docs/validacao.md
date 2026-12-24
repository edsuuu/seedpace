# Validação da v1

QA, 23/12/2026, segunda passagem. Máquina: Apple M2 (8 núcleos, 24 GB), macOS 27.2.1, rustc 1.97.1. Clone local limpo do commit `1f2708c` em pasta temporária, seguindo o README. O código é o mesmo da primeira passagem (`42788da`); tudo abaixo foi executado de novo, salvo onde está dito. Toda a rede foi em `127.0.0.1`, com conteúdo gerado na hora.

**Resultado dos 25 critérios, depois das correções de 23/12/2026: 23 passaram, nenhum falhou, 2 não testados por inteiro (1 e 12).** Dos pedidos do dono que valem para todos os projetos, 1 não foi testado (janela no `appassert`).

O QA tinha reprovado os critérios 15 e 24, o teste da página e a promessa do `--so-local`. Quem corrigiu refez só esses pontos, na pasta de trabalho; as linhas marcadas com "refeito" são dessa rodada, e o QA ainda não as repetiu.

A tela do Mac continuou bloqueada. Nenhuma tecla real chegou à janela e a árvore de acessibilidade da janela real não foi lida. A janela, compilada com `--release`, foi operada pelo próprio `--roteiro`, que injeta as teclas por dentro do app, e fotografada por ela mesma.

## Comandos de base, no clone limpo

| Comando | Resultado |
| --- | --- |
| `cargo build --release --locked` | saída 0, 273 s |
| `cargo build --workspace --locked` | saída 0, 133 s |
| `cargo test --workspace --locked` | saída 0, 223 passaram, 0 falharam, 3 ignorados, 519 s. Refeito: saída 0, 230 passaram, 0 falharam, 3 ignorados |
| `cd qa && npx playwright test` | refeito: saída 0, 87 passaram (Chromium, Firefox e WebKit), 1,6 min |
| `cargo test -p correnteza-motor --locked --test carga -- --ignored --nocapture --test-threads=1` | saída 0, 3 passaram |
| `cargo test -p correnteza-tela --release --locked --test lista dez_mil -- --nocapture` | saída 0 |
| `cargo test -p correnteza-cli --locked --test hostil -- --nocapture --test-threads=1` | saída 0, 2 passaram |
| `cargo fmt --check` e `cargo clippy --workspace --locked -- -D warnings` | saída 0 |
| `python3 scripts/licencas.py --confere` | 646 dependências, todas com licença permitida |
| `scripts/evidencias.sh` e `scripts/site-prints.sh` | não repetidos: a fila da tela não liberou a vez. Na primeira passagem, com o mesmo código, saíram com 0. Refeito: `site-prints.sh` saiu com 0; `evidencias.sh` mudou uma tecla e não foi rodado |

Os tempos são com outras equipes usando a máquina.

## Critérios

| Nº | Critério | Estado | Evidência |
| --- | --- | --- | --- |
| 1 | Compila e testa | não testado | macOS ARM64: compilação e 223 testes passaram. O CI está escrito para os três sistemas e nunca rodou, então não há prova de Linux, de Windows nem dos `.exe`. |
| 2 | Baixar por `.torrent` | passou | `correnteza baixar` dos três exemplos: saída 0 e SHA-256 de todos os arquivos igual ao da origem (4,6 s, 8,6 s e 16,6 s). |
| 3 | Magnet | passou | CLI: "buscando metadados"; `kill -9` e reabrir mantém; `--pasta` e `--so 0,1` valeram quando o semeador subiu; `remover` durante a busca não deixa arquivo. Janela: Esc cancela e a lista fica vazia; fechada durante a busca e reaberta, mostra "aguardando escolha" (conta em "Parados") com o botão "Escolher pasta e arquivos". |
| 4 | Pasta e arquivos | passou | `arquivos` lista sem criar nada e o diálogo mostra "Vai para". 2 de 3: total 8.391.608 B, os dois iguais, o terceiro só com o pedaço dividido (62.536 B). Marcado depois pelo teclado, baixou e ficou igual. Arquivo alheio sem confirmação, arquivo maior com `--usar-existentes` e arquivo de outro torrent da lista: saída 1 e conteúdo intacto. Ver O4. |
| 5 | Lista | passou | As oito colunas aparecem na janela. Com `--json`, 23 intervalos entre retratos: média e maior de 0,50 s. O atraso entre o motor e o pixel não foi medido à parte. |
| 6 | Estados | passou | Suíte: `detalhe_em_cada_estado`, `cada_estado_diz_o_que_acontece_e_oferece_o_que_da_para_fazer`, `pausar_durante_a_conferencia_mostra_parado_e_retomar_volta_a_verificar`. Nesta passagem a janela mostrou baixando, semeando, parado, com erro, buscando metadados e concluído; "verificando" e "na fila" apareceram na linha de comando. |
| 7 | Fila | passou | `fila_respeita_o_maximo_a_ordem_e_a_pausa_da_pessoa`, na suíte. Carga: 20 torrents com fila de 2, pico de 2, todos concluíram. |
| 8 | Limites | passou | Binário `--release`, 10,5 s: descida 1030,1 KiB/s, subida 1024,0 KiB/s (teto 1228,8). Ao vivo, pelos ajustes da janela: 3,0 MiB/s, 502,9 KiB/s com limite de 500K, e de volta a 3,0 MiB/s sem reiniciar. |
| 9 | Semeadura | passou | Outro cliente local baixou o arquivo inteiro. Pausar e retomar duas vezes manteve 16.908.288 B enviados. `--ate-ratio 1.0` com subida de 1 MiB/s parou em 1,038 e continuou "concluído", com o mesmo ratio, 7 s depois de reabrir. |
| 10 | Retomada | passou | `kill -9` no meio e 1 MiB zerado: "verificando", retomou em 50%, concluiu e o SHA-256 confere. Fechamento normal não confere tudo: 1 MiB zerado com o app fechado só foi percebido por `verificar`. |
| 11 | Ações | passou | CLI: pausar e retomar; id inexistente sai com 1; apagar poupa `notas.txt` e lista o que não deu para apagar. Pasta sumida: "com erro", e volta com `retomar` no CLI e com Espaço na janela. Janela, pelo teclado: pausar, retomar, remover sem apagar (arquivos ficam) e remover apagando (somem). |
| 12 | Importar | não testado | Por argumento passou, no CLI e na janela: três mais um repetido dão três linhas. O diálogo do sistema e o arrastar de verdade não foram usados; o arrastar só tem teste simulado (`soltar_na_janela_abre_os_torrents_e_diz_o_que_ficou_de_fora`). |
| 13 | Caminho seguro | passou | `..`, nome vazio de caminho absoluto, barra no nome, quebra de linha, NUL e link simbólico para fora (na pasta e na subpasta): saída 1 e nada criado fora. `E.T.` com `cap: 1.txt` baixou igual. Regras do Windows só por parâmetro, nos testes do `nucleo`. |
| 14 | Leitura limitada | passou | `.torrent` de 33 MiB: saída 1, com pico de 10,2 MiB de memória. Teste `hostil`: resposta gigante, lixo e sem fim levam o RSS de 22.752 a 27.168 KiB; enxurrada de endereços, de 22.352 a 33.888 KiB. O teto é crescer menos de 64 MiB, e o torrent concluiu pelo tracker bom. |
| 15 | Teclado | passou | Refeito. As listas dos diálogos (remover, arquivos que já existem, avisos e erro) recebem o foco e rolam com setas, PageUp, PageDown, Home e End. `remover_apagando_mostra_todos_os_nomes_so_pelo_teclado` chega ao nono nome sem mouse. O resto já funcionava pelo teclado, com as teclas injetadas pelo app: abrir, colar, escolher arquivos, pausar, retomar, filtrar, ajustes, remover, Esc. O foco fica visível e segue a ordem de leitura. A lista nova foi testada pela suíte, não na janela real. |
| 16 | Leitor de tela | passou | Suíte: `nenhum_controle_fica_sem_nome_e_a_lista_diz_o_total` e `linha_diz_nome_estado_progresso_velocidade_e_tempo`. VoiceOver: não testado. Árvore da janela real: não testada (tela bloqueada). |
| 17 | Lista longa | passou | `--release`, 10.000 linhas: 0,47 ms por quadro, 2,79 ms com tudo selecionado, 3,60 ms com retrato novo, com a máquina carregada. Na primeira passagem, 0,14, 0,30 e 0,70 ms. Teclas: `setas_home_end_e_paginas_andam_e_mantem_a_linha_a_vista`. |
| 18 | Tema | passou | `texto_passa_de_4_5_e_controle_foco_e_agua_passam_de_3`. Janela real fotografada em 960x600, 1024x640, 1440x900 e 1600x1000 nos dois temas, e olhada: sem corte, sobreposição nem rolagem horizontal. As imagens guardadas em `docs/evidencias/design/` incluem 1280x800. |
| 19 | Telas completas | passou | `docs/evidencias/design/lista-*`: vazio, buscando, erro, concluído, nome longo e muitos dados, nos dois temas. O teste `imagens` da suíte compara com elas e passou. |
| 20 | Uma instância | passou | Segundo CLI e segunda janela (em roteiro) saem com 3 e "já está aberto"; `correnteza.json` igual. O aviso em diálogo do sistema não foi visto. |
| 21 | Limpeza | passou | Depois do roteiro de QA e depois da suíte, `pgrep` e `lsof` voltaram vazios. |
| 22 | Sem dados pessoais | passou | `git grep -nIE "/Users/[a-z]\|/home/[a-z]"` não acha nada. Prints e vídeo só têm nomes de exemplo e `~/Downloads`. |
| 23 | README | passou | Clone local, compilar, exemplo `demo`, baixar pelo CLI e pela janela: SHA-256 igual. Na janela, o Enter veio do `--roteiro` e a pasta pessoal era temporária. O `git clone` do README ainda falha, porque o repositório não está no GitHub. |
| 24 | Página | passou | Refeito. O vídeo gravado do app fica na primeira dobra, logo abaixo do canal, com controles, capa e legenda, e não toca sozinho. `scripts/site-prints.sh` conferiu 375, 768 e 1440 px, sem JavaScript e com movimento reduzido, e tocou o vídeo no Chrome. |
| 25 | Repositório | passou | `LICENSE` Apache-2.0, `NOTICE`, `licencas-terceiros.md`, guia, conduta, segurança, modelos de issue e PR, `ci.yml`, `pages.yml` e `docs/primeiras-tarefas.md`. Nenhum link relativo quebrado nos `.md`. |

## Pedidos do dono fora dos 25 critérios

De `programa/OBJETIVO.md`, que vale mais que o plano.

| Pedido | Estado | Evidência |
| --- | --- | --- |
| Página testada no Playwright em Chromium, Firefox e WebKit, a 320, 375, 768, 1024, 1440 e 1920 px, com o teste no repositório e no CI | passou aqui; o CI nunca rodou | Refeito. `qa/pagina.spec.mjs`: 87 casos, nos dois temas, com e sem movimento reduzido. Confere rolagem lateral, corte, sobreposição, alvo de 24 px, imagem, console, contraste e Tab. Rodado contra a página antiga, reprova os três links do rodapé (19 px) e a falta do vídeo. O job `pagina` está no `ci.yml`. |
| Janela testada com o `appassert`, com escala de 100, 125 e 150% | não testado | Não há teste no repositório. A tentativa parou em `app_unresponsive: a tela do Mac está bloqueada`, e o `doctor` diz que falta a permissão de Gravação de Tela. |

## Defeitos achados e corrigidos

Ficam aqui os passos que os mostravam. As decisões estão em `docs/decisoes.md`.

### D0. `--so-local` falava com a internet

1. Abrir com `--so-local` um `.torrent` com um tracker fora de `127.0.0.1`.

Esperado: nada sai do computador, como dizem o README e a ajuda. Obtido: o tracker era chamado e pares de qualquer endereço eram aceitos.

**Corrigido.** Testes: `tracker_fora_de_127_0_0_1_nao_e_chamado` (falhava antes) e `so_local_descarta_par_de_fora_venha_do_tracker_ou_de_outro_par`.

### D1. Lista do diálogo de remover não rola pelo teclado (critério 15)

Já declarado nos limites do README, mas descumpre o critério.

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

- **O1.** `--ate-ratio 1.0` passa um pouco do alvo, porque o ratio é conferido a cada volta do laço: 1,038 com subida de 1 MiB/s. Sem limite de subida, 1,67 na primeira passagem.
- **O2.** Com vaga livre, o torrent novo aparece por um instante como "na fila" antes de "baixando".
- **O3.** `correnteza criar` guarda os arquivos na ordem do disco, sem ordenar. `arquivos`, os índices de `--so` e o diálogo de remover seguem essa ordem.
- **O4.** "Destino de outro torrent" é conferido por arquivo, como diz a arquitetura. Dois torrents com o mesmo nome de pasta e arquivos diferentes dividem a pasta; remover um apagando não tocou no arquivo do outro.
- **O5.** Nos ajustes, Enter dentro de um campo não salva; é preciso chegar a "Salvar".

## Prints e vídeo

- `site/midia/janela-*.png`: seis imagens da janela real, todas usadas na página.
- `site/midia/demo.mp4`: 54 s, 1280x800, H.264, gravado do app real na primeira passagem com `--filme`. Revisto agora em folha de contato: escolher arquivos, canal enchendo, pausar, fila andando e semeando. Está na primeira dobra da página.
- Regravados nas correções: `docs/evidencias/design/site-*.png` e `lista-ajustes-*.png` (o foco agora abre em "Pasta padrão"). As imagens da janela real e o vídeo são os da primeira passagem.
