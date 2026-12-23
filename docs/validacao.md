# Validação da v1

QA (T8), 23/12/2026. Máquina: Apple M2 (8 núcleos, 24 GB), macOS 27.2.1, rustc 1.97.1. Clone local limpo do commit `42788da` em pasta temporária. Toda a rede foi em `127.0.0.1`, com conteúdo gerado na hora.

**Resultado: 21 passaram, 2 falharam (15 e 24), 2 não testados por inteiro (1 e 12).**

A tela do Mac ficou bloqueada durante a sessão. Por isso nenhuma tecla real chegou à janela e a árvore de acessibilidade da janela real não pôde ser lida. A janela foi operada pelo próprio `--roteiro`, que injeta as teclas por dentro do app, e fotografada por ela mesma.

## Comandos de base, no clone limpo

| Comando | Resultado |
| --- | --- |
| `cargo build --release --locked` | saída 0, 724 s |
| `cargo build --workspace --locked` | saída 0, 366 s |
| `cargo test --workspace --locked` | saída 0, 223 passaram, 0 falharam, 3 ignorados, 1194 s |
| `cargo test -p correnteza-motor --locked --test carga -- --ignored` | saída 0, 3 passaram |
| `cargo test -p correnteza-tela --release --locked --test lista dez_mil` | saída 0 |
| `cargo fmt --check` e `cargo clippy --workspace --locked -- -D warnings` | saída 0 |
| `python3 scripts/licencas.py --confere` | 646 dependências, todas com licença permitida |
| `scripts/evidencias.sh` | saída 0, 34 imagens da janela |
| `scripts/site-prints.sh` | saída 0 |

Os tempos são com outras equipes usando a máquina.

## Critérios

| Nº | Critério | Estado | Evidência |
| --- | --- | --- | --- |
| 1 | Compila e testa | não testado | macOS ARM64: compilação e 223 testes passaram. O CI está escrito para os três sistemas e nunca rodou, então não há prova de Linux, de Windows nem dos `.exe`. |
| 2 | Baixar por `.torrent` | passou | `correnteza baixar` dos três exemplos: saída 0 e SHA-256 de todos os arquivos igual ao da origem. |
| 3 | Magnet | passou | CLI: "buscando metadados", fechar e reabrir mantém, `remover` não deixa arquivo; `--pasta` e `--so` valeram depois de `kill -9` antes dos metadados. Janela: Esc cancela e a lista fica vazia; fechar durante a busca mantém; reaberta com metadados, fica "aguardando escolha" (conta em "Parados") e "Escolher pasta e arquivos" baixou os três com conteúdo igual. |
| 4 | Pasta e arquivos | passou | Diálogo mostra nomes, tamanhos e "Vai para". 2 de 3: total 8.391.608 B, os dois iguais, o terceiro só com o pedaço dividido (62.536 B). Marcado depois pelo teclado, baixou e ficou igual. Arquivo alheio sem confirmação, arquivo maior com `--usar-existentes` e destino de outro torrent: saída 1 e conteúdo intacto. |
| 5 | Lista | passou | As oito colunas aparecem nas imagens. Com `--json`, 31 retratos num download: intervalo médio de 0,52 s e maior de 0,98 s. O atraso entre o motor e o pixel não foi medido à parte. |
| 6 | Estados | passou | `detalhe_em_cada_estado`, `cada_estado_diz_o_que_acontece_e_oferece_o_que_da_para_fazer` e `pausar_durante_a_conferencia_mostra_parado_e_retomar_volta_a_verificar`. No app real apareceram os oito: baixando, semeando, parado, na fila, buscando metadados e concluído na janela; verificando e com erro na linha de comando. |
| 7 | Fila | passou | `fila_respeita_o_maximo_a_ordem_e_a_pausa_da_pessoa`; 20 torrents com fila de 2, pico de 2. Na janela com máximo 1: o próximo entrou quando o primeiro concluiu, o pausado não voltou sozinho e "topo" pelo teclado trocou quem baixa. |
| 8 | Limites | passou | 1 MiB/s por 10 s: descida 1023,8 KiB/s, subida 1023,7 KiB/s. Tirar o limite ao vivo: `limites_mudam_com_o_download_rodando`. |
| 9 | Semeadura | passou | Outro cliente local baixou o conteúdo inteiro. 20 pausas sem diminuir o enviado. `--ate-ratio 1.0` com subida de 1 MiB/s parou em 1,029 e ficou "concluído"; o ratio foi o mesmo depois de reabrir. Sem limite de subida, ver a observação O1. |
| 10 | Retomada | passou | `kill -9` no meio: "verificando", retoma em 46% e o SHA-256 confere; com 1 MiB zerado, também confere. Fechamento normal não confere tudo: um trecho zerado com o app fechado só foi refeito por `verificar`. |
| 11 | Ações | passou | CLI: pausar e retomar; id inexistente sai com 1; pasta sumida fica "com erro" e `retomar` recupera; apagar poupa `notas.txt` e lista o que não deu para apagar. Janela, pelo teclado: pausar, retomar, remover sem apagar (arquivos ficam) e remover apagando (somem). |
| 12 | Importar | não testado | Por argumento passou: três mais um repetido dão três linhas. O diálogo do sistema e o arrastar de verdade não foram usados; o arrastar só tem teste simulado (`soltar_na_janela_abre_os_torrents_e_diz_o_que_ficou_de_fora`). |
| 13 | Caminho seguro | passou | `..`, nome vazio de caminho absoluto, separador, caractere de controle e link para fora: saída 1 e nada criado. Pasta `E.T.` com `cap: 1.txt` baixou igual. Regras do Windows só por parâmetro, nos testes do `nucleo`. |
| 14 | Leitura limitada | passou | `.torrent` de mais de 32 MiB: saída 1, lista vazia. `cargo test -p correnteza-cli --locked --test hostil -- --nocapture`: resposta gigante, lixo e sem fim levam o RSS de 22.400 a 27.520 KiB; enxurrada de endereços, de 22.064 a 34.704 KiB. O teto é crescer menos de 64 MiB, e o torrent concluiu pelo tracker bom. |
| 15 | Teclado | falhou | Defeito D1: no diálogo de remover, 5 de 9 nomes só aparecem rolando com o mouse. O resto do critério funcionou pelo teclado, com as teclas injetadas pelo app (ver D2 sobre a ordem do foco). |
| 16 | Leitor de tela | passou | `nenhum_controle_fica_sem_nome_e_a_lista_diz_o_total` e `linha_diz_nome_estado_progresso_velocidade_e_tempo`. VoiceOver: não testado. Árvore da janela real: não testada (tela bloqueada). |
| 17 | Lista longa | passou | `--release`, 10.000 linhas: 142 µs por quadro, 302 µs com tudo selecionado, 701 µs com retrato novo. Teclas: `setas_home_end_e_paginas_andam_e_mantem_a_linha_a_vista`. |
| 18 | Tema | passou | `texto_passa_de_4_5_e_controle_foco_e_agua_passam_de_3`. Imagens da janela em 960x600, 1280x800 e 1600x1000, com o tamanho conferido pelo script; amostra olhada nos dois temas, sem corte nem sobreposição. |
| 19 | Telas completas | passou | `docs/evidencias/design/lista-*`: vazio, buscando, erro, concluído, nome longo e muitos dados, nos dois temas. |
| 20 | Uma instância | passou | Segunda linha de comando e segunda janela (em modo de roteiro) saem com 3 e "já está aberto"; `correnteza.json` igual. O aviso em diálogo do sistema não foi visto. |
| 21 | Limpeza | passou | Depois da suíte e no fim do QA, `pgrep` e `lsof` voltaram vazios. |
| 22 | Sem dados pessoais | passou | `git grep` não acha caminho de usuário; o vídeo e os prints novos só têm os nomes de exemplo e `~/Downloads`. |
| 23 | README | passou | Clone local, compilar, `--example demo`, baixar pelo CLI e pela janela: SHA-256 igual. Na janela, o Enter veio do `--roteiro` e a pasta pessoal era temporária. O `git clone` do GitHub não foi testado (não publicado). |
| 24 | Página | falhou | Defeito D3: a página não tem o vídeo. O resto passou em 375, 768 e 1440 px, claro e escuro, sem JavaScript e com movimento reduzido. |
| 25 | Repositório | passou | `LICENSE` Apache-2.0, `NOTICE`, `licencas-terceiros.md`, guia, conduta, segurança, modelos de issue e PR, `ci.yml`, `pages.yml` e `docs/primeiras-tarefas.md`. |

## Defeitos para o dev

### D1. Lista do diálogo de remover não rola pelo teclado (critério 15)

Já declarado nos limites do README, mas descumpre o critério.

1. Criar um torrent de uma pasta com 9 arquivos e adicionar com `--usar-existentes --parado`.
2. Abrir a janela, selecionar, `Delete`, marcar "Apagar também os arquivos".
3. Tentar ler a lista com Tab, setas, PageDown e End.

Esperado: chegar aos 9 nomes. Obtido: ficam sempre os mesmos 4; o foco só passa pela caixa e pelos dois botões.

### D2. Foco anda da direita para a esquerda nos grupos alinhados à direita

1. Abrir a janela com um torrent baixando, selecionar na lista.
2. Apertar Tab várias vezes.

Esperado: ordem de leitura. Obtido: engrenagem antes do filtro; no detalhe, "Abrir pasta", "Verificar de novo", descer, subir, topo; no rodapé dos diálogos, o botão principal antes de "Cancelar".

### D3. A página não mostra o vídeo (critério 24)

1. Abrir `site/index.html`.

Esperado: vídeo do app real na primeira dobra, ao lado do canal. Obtido: só o canal e a imagem parada; não há `<video>` no HTML. O arquivo já está em `site/midia/demo.mp4` (54 s, 1280x800, 599 KiB). A T7 não deixou o lugar e a T8 não edita a página.

## Observações

- **O1.** `--ate-ratio 1.0` sem limite de subida parou em 1,67: em loopback, 4 MiB saem antes da próxima volta do laço. Com 1 MiB/s, 1,029.
- **O2.** Com vaga livre, o torrent novo aparece por um instante como "na fila" antes de "baixando".
- **O3.** `correnteza criar` guarda os arquivos na ordem do disco, sem ordenar. `arquivos`, os índices de `--so` e o diálogo de remover seguem essa ordem.

## Medidas

| O quê | Resultado |
| --- | --- |
| Abrir a janela, desenhar 60 quadros e sair (`--release --fumaca`, 5 vezes, tela bloqueada) | 1,22 a 1,30 s |
| Loopback sem limite, 512 MiB de um `correnteza` para outro | 3,1 s, cerca de 163 MiB/s, SHA-256 igual |
| Exemplo do README, semeador limitado a 3 MiB/s | 48 MiB em 16,6 s |

## Prints e vídeo

- `site/midia/janela-lista-*.png`: refeitos pelo `scripts/evidencias.sh` neste clone.
- `site/midia/demo.mp4`: gravado com `--filme` no binário `--release` e montado com `ffmpeg`. Mostra escolher arquivos, o canal enchendo, pausar, a fila andando (máximo de 1) e a semeadura, com descida limitada a 2 MiB/s. Os 540 quadros foram revistos em folhas de contato.
