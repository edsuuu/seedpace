# Primeiras tarefas

Dez lugares para começar, do menor para o maior. Abra uma issue antes, para duas pessoas não fazerem o mesmo.

1. **Dizer como foi no Windows ou no Linux.** Compilar, rodar o exemplo do README e abrir a janela. Relatar o que funcionou e o que não funcionou, com o sistema e a versão.
2. **Enviar ao projeto `rqbit` o teto da resposta do tracker e o modo só loopback.** O diff e o motivo estão em `third_party/librqbit-tracker-comms/ALTERACOES.md`. Aceitos lá, a pasta `third_party/` e o `[patch.crates-io]` saem.
3. **Criar a pasta de `--pasta` quando ela não existe**, ou dizer isso com clareza. Hoje o erro é "No such file or directory" (`crates/engine/src/destino.rs`).
4. **Mostrar inteiro, pelo teclado, o nome cortado no meio.** Hoje ele só aparece na dica do mouse (`linha_cortada`, em `crates/ui/src/dialogos.rs`).
5. **Perguntar antes em `correnteza remover --apagar-arquivos`** quando há arquivo escolhido que já estava na pasta, com uma opção para não perguntar.
6. **Tratar `SIGTERM` como o Ctrl-C** no `seedpace`, para um `kill` comum não custar a conferência de tudo.
7. **Fontes para chinês, japonês e coreano** na janela, a partir das fontes do sistema.
8. **Limitar os pares que vêm de PEX e da DHT**, e somar o teto de endereços entre trackers. Hoje o teto é por tracker e o motor guarda todos os outros. Medir a memória antes e depois (`docs/medicoes.md`).
9. **Trocar a porta sorteada quando ela já está ocupada**, em vez de falhar ao abrir.
10. **Fila que pula torrent sem pares** há alguns minutos, sem ficar pausando e retomando os outros. O motivo de não ter entrado está em `docs/decisoes.md`.
