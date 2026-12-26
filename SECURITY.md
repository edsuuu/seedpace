# Segurança

Não abra issue pública para uma falha de segurança. Use "Report a vulnerability" na aba Security do repositório (relato privado do GitHub), com os passos para reproduzir, o sistema e a versão (`seedpace --version`).

Interessam em especial: escrita ou apagamento fora da pasta escolhida, a partir do que vem no `.torrent`, no magnet ou nos pares; arquivo da pessoa sobrescrito ou cortado sem confirmação ao adicionar um torrent (arquivo de torrent que já está na lista é baixado por cima se for editado, como diz o README); consumo sem limite de memória ou disco provocado por tracker ou par; e tráfego para fora de `127.0.0.1` quando `--local-only` está ligado.

Não mande `.torrent` nem magnet com chave pessoal de tracker no relato.

Só a versão mais recente recebe correção. Os limites de hoje estão no [README](README.md#limites-conhecidos).
