# Validação

Passagem de 26/12/2026, na branch `work/english`, depois da passagem do código para o inglês, da fonte nova e da página nova. Máquina: Apple M2 (8 núcleos, 24 GB), macOS 27.2.1, rustc 1.97.1. Rede só em `127.0.0.1`, com conteúdo gerado na hora. Tudo abaixo foi executado nesta passagem, salvo onde está dito.

A passagem anterior, a única em que alguém operou a janela real critério por critério, está em [evidencias/validacao-2026-12-24.md](evidencias/validacao-2026-12-24.md).

## Comandos de base

| Comando | Resultado |
|---|---|
| `cargo test --workspace --locked -j 4` | saída 0: 232 passaram, 0 falharam, 3 ignorados (os de carga, na linha mais abaixo), em 8 min 37 s com a compilação |
| `cargo fmt --check` | saída 0 |
| `cargo clippy --workspace --locked -j 4 -- -D warnings` | saída 0, sem aviso |
| `python3 scripts/licenses.py --confere` | saída 0: 646 dependências, todas com licença permitida. Regerado antes com `python3 scripts/licenses.py`, o arquivo não mudou |
| `cargo build --workspace --examples --bins --locked -j 4` | saída 0 |
| `scripts/smoke.sh` | saída 0: baixou o exemplo, comparou com a origem, abriu a janela, desenhou 60 quadros e gravou a imagem, que foi olhada |
| `cargo test -p seedpace-engine --locked -j 4 --test load -- --ignored --nocapture --test-threads=1` | saída 0: 3 passaram, em 53 s |
| `cargo build --release --locked -j 4` | saída 0 (só o que faltava compilar) |

## No GitHub

| Execução | Commit | Job | Resultado |
|---|---|---|---|
| CI `51894667447` | `2e62def` | `code (ubuntu-latest)` | passou: 216 testes, 3 de carga ignorados, em 23 min |
| | | `code (windows-latest)` | passou: 190 testes, 3 de carga ignorados, em 37 min |
| | | `dependencies` | passou |
| CI [51937408953](https://github.com/edsuuu/seedpace/actions/runs/51937408953) | `18da8cd`, na `main` | `code (macos-latest)` | passou: 232 testes, 3 de carga ignorados, em 17 min |
| | | `code (ubuntu-latest)` | passou: 216 testes, 3 de carga ignorados, em 15 min |
| | | `code (windows-latest)` | passou: 190 testes, 3 de carga ignorados, em 16 min |
| | | `dependencies` | passou |
| Page `51887655483` | `538e9e2` | `page` | passou: 114 casos em Chromium, Firefox e WebKit |
| Page [51907187435](https://github.com/edsuuu/seedpace/actions/runs/51907187435) | `5aff1a0`, na `main` | `page` | passou: 117 casos em Chromium, Firefox e WebKit |
| pages [51907187537](https://github.com/edsuuu/seedpace/actions/runs/51907187537) | `5aff1a0`, na `main` | publicação | passou: <https://edsuuu.github.io/seedpace/> responde 200 com o mesmo HTML da `main` |

O `ci.yml` não roda em envio que só muda documentos, e o `page.yml` só roda quando muda a página. Entre `2e62def` e `18da8cd` nenhum arquivo do aplicativo mudou: fora de `docs/` e dos `.md`, só o próprio `ci.yml`, um caso novo em `qa/page.spec.mjs` e a correção de `site/pieces.js` que ele cobre.

## Os 25 critérios

Os critérios estão em [objetivo.md](objetivo.md). "Suíte" é `cargo test --workspace --locked`; os nomes são de testes dela. Três estados: **passou** (refeito agora por inteiro), **não refeito** (vale a passagem de 24/12; a coluna diz o que foi conferido agora) e **não testado**.

| Nº | Critério | Estado | Comando e prova desta passagem |
|---|---|---|---|
| 1 | Compila e testa | passou | Suíte neste Mac e execução [51937408953](https://github.com/edsuuu/seedpace/actions/runs/51937408953) em macOS, Linux e Windows. `seedpace.exe` e `seedpace-app.exe` estão no artefato da `51894667447`. |
| 2 | Baixar por `.torrent` | passou | Suíte: `creates_downloads_and_the_files_match`, que compara SHA-256. Exemplo do README com o binário `--release`: arquivos iguais aos da origem (`diff -r`). |
| 3 | Magnet | passou | Suíte: os sete testes de `magnet.rs`, `magnet_killed_before_metadata_keeps_the_dir_and_the_files` e `canceling_a_magnet_search_abandons_it_and_leaving_it_searching_does_not`. Magnet do exemplo do README: arquivos iguais. |
| 4 | Pasta e arquivos | passou | Suíte: `downloads_only_the_selected_files`, `selecting_one_more_file_downloads_what_was_missing`, `foreign_file_with_same_name_is_rejected_and_unchanged`, `larger_file_is_rejected_even_with_confirmation`, `destination_of_another_listed_torrent_is_rejected`. |
| 5 | Lista | não refeito | Suíte: `row_tells_name_state_progress_speed_and_time` e `session_with_every_state` (as oito colunas). O tempo entre o motor mudar e a linha mudar não foi medido de novo. |
| 6 | Estados | passou | Suíte: `details_in_each_state`, `each_state_tells_what_is_happening_and_offers_what_can_be_done`, `pausing_during_the_check_shows_stopped_and_resuming_verifies_again`. |
| 7 | Fila | passou | Suíte: `queue_respects_the_maximum_the_order_and_the_users_pause`. Carga: 20 torrents com fila de 2, pico de 2 baixando, todos concluíram em 5,3 s. |
| 8 | Limites | passou | Carga: com 1 MiB/s, 1023,9 KiB/s de descida e 1023,9 KiB/s de subida em 10 s. Suíte: `limits_change_while_the_download_runs`. |
| 9 | Semeadura | passou | Suíte: `uploaded_never_resets_and_the_ratio_target_still_holds` e `until_ratio_stops_the_torrent_at_the_target`. Carga: 20 pausas sem o enviado diminuir, ratio 0,18 igual depois de reabrir. |
| 10 | Retomada | passou | Suíte: `killed_midway_verifies_and_completes`, `killed_midway_with_a_zeroed_section_downloads_it_again`, `clean_close_reopens_without_a_full_check`. |
| 11 | Ações | não refeito | Suíte: `removing_with_delete_takes_only_the_torrents_files_and_reports_what_stayed`, `unknown_id_is_an_error_in_every_action`, `verify_with_the_dir_missing_fails_and_resuming_recovers`, `requests_reach_the_engine_and_what_the_person_had_stays`. Faltou repetir pausar, retomar e remover na janela real. |
| 12 | Importar | não testado | Por argumento passou, na janela do exemplo do README. O diálogo do sistema e o arrastar de verdade nunca foram usados; soltar só tem teste simulado (`dropping_on_the_window_opens_the_torrents_and_tells_what_was_left_out`). |
| 13 | Caminho seguro | passou | Suíte: `every_form_of_dangerous_path_is_rejected_and_nothing_is_created`, `symlink_leading_outside_the_dir_is_rejected`, `dir_named_e_t_and_file_with_a_colon_download`, `windows_rules_apply_only_on_windows`. |
| 14 | Leitura limitada | passou | Suíte: `torrent_of_33_mib_is_rejected_even_with_a_valid_start`, `huge_junk_and_endless_responses_do_not_bloat_the_process`, `swarm_of_addresses_does_not_bloat_the_process` (falham se o processo crescer 64 MiB). |
| 15 | Teclado | não refeito | Suíte: `tab_visits_everything_and_the_list_takes_a_single_stop`, `buttons_shortcuts_and_settings_send_requests_to_the_app`, `remove_and_erase_shows_every_name_by_keyboard_alone`. Na janela real, só Enter no diálogo de adicionar. |
| 16 | Leitor de tela | passou | Suíte: `no_control_is_unnamed_and_the_list_tells_the_total` e `screen_reader_that_focuses_a_row_acts_on_it`. VoiceOver: não testado. |
| 17 | Lista longa | não refeito | Suíte: `arrows_home_end_and_pages_move_and_keep_the_row_in_view`. O teto de 4 ms só vale com `--release`, e `ten_thousand_rows_cost_less_than_4_ms_per_frame` não rodou assim agora. |
| 18 | Tema | passou | Suíte: `text_passes_4_5_and_control_focus_and_water_pass_3` e as imagens de `snapshots.rs` em 960x600, 1280x800 e 1600x1000, nos dois temas. |
| 19 | Telas completas | passou | Suíte: `snapshots.rs` compara com `docs/evidencias/design/list-*.png`: vazio, buscando, erro, concluído, nome longo e muitos dados, nos dois temas. |
| 20 | Uma instância | passou | Suíte: `second_instance_is_rejected_and_the_state_is_untouched` e `changes_are_saved_and_the_second_instance_exits_with_3`. O aviso em diálogo do sistema não foi visto. |
| 21 | Limpeza | passou | Depois de tudo, `pgrep -fl "target/(debug\|release)/(seedpace\|examples/demo)"` e `lsof -nP -iTCP:4250-4259 -sTCP:LISTEN` voltaram vazios. |
| 22 | Sem dados pessoais | passou | `git grep -nIE "/Users/[a-z]\|/home/[a-z]"` não acha nada. As imagens abertas nesta passagem só têm conteúdo de exemplo e `~/Downloads`. |
| 23 | README | passou | Seguido com os binários `--release`: `.torrent` e magnet pela linha de comando e a imagem de disco pela janela, os três iguais à origem. Na janela, o Enter veio do `--script`, e a pasta pessoal era temporária. Foi na pasta de trabalho, não num clone limpo. O repositório era privado nesta passagem. Agora é público, e o `git clone` por https funcionou sem credencial, no commit `18da8cd`; os passos seguintes não foram refeitos a partir dele. |
| 24 | Página | passou, com uma diferença | Execução `51887655483`: 114 casos em Chromium, Firefox e WebKit, de 320 a 1920 px, com e sem JavaScript e movimento reduzido. A diferença: o vídeo e o print ficam dentro da linha `compilar-e-usar`, não na primeira dobra, por decisão da ficha de design. |
| 25 | Repositório | passou | `test -e` em `LICENSE`, `NOTICE`, `licencas-terceiros.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `.github/` e `docs/primeiras-tarefas.md`, e um laço nos links relativos dos `.md`: nenhum quebrado. |

## Pedidos do dono fora dos 25 critérios

| Pedido | Estado | Evidência |
|---|---|---|
| Página testada em Chromium, Firefox e WebKit, com o teste no repositório e no CI | passou | `qa/page.spec.mjs`, no workflow `Page`, execução `51887655483`. |
| Código em inglês | cumprido | Crates, scripts, página, testes, comandos, opções, JSON e nomes em disco. Texto de tela, comentário e documento em português. |
| Uma linguagem por projeto | resolvido pelo dono | Em 26/12/2026 ele autorizou manter os scripts em Python (`scripts/licenses.py`). O aplicativo é todo em Rust. `assets/fonts/converter.swift` só converte as fontes de WOFF2 para TTF com o CoreText do macOS, à mão, quando uma fonte muda: não entra na compilação, no CI nem no programa. O teste da página (`qa/`) é em Node, por causa do Playwright. |
| Janela testada com o `appassert`, em 100, 125 e 150% | não testado | Não há teste no repositório. |

## Defeito achado e corrigido

**Teste intermitente do magnet.** Na execução `51887655502`, no Linux, `saved_request_rejected_by_the_destination_fails_and_accepts_another_dir` esperou 60 s pelos metadados e falhou; repetido, passou.

A causa estava em `start_seeder`, no apoio dos testes. Ele esperava o torrent ficar "concluído", e nesse instante a librqbit ainda o tem parado e recusa conexões ("torrent is not live"). Se o magnet chegasse ao semeador nessa janela, a única tentativa se perdia e a próxima só viria em 2 minutos. Com o estado impresso na volta da função antiga, ela devolveu "concluído" nas 5 vezes em que foi chamada em `magnet.rs`. Agora ela espera "semeando". A falha em si não foi reproduzida aqui: a ligação com ela vem da leitura do código das duas partes.

O defeito era do teste, não do aplicativo. O que ele mostra do aplicativo está nas [pendências](decisoes.md#pendências).
