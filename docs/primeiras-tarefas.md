# Primeiras tarefas

Dez lugares para começar, do menor para o maior. Abra uma issue antes, para duas pessoas não fazerem o mesmo.

1. **Dizer como foi no Windows ou no Linux.** Compilar, rodar o exemplo do README e abrir a janela. Relatar o que funcionou e o que não funcionou, com o sistema e a versão.
2. **Enviar ao projeto `rqbit` o teto da resposta do tracker.** O diff e o motivo estão em `terceiros/librqbit-tracker-comms/ALTERACOES.md`. Aceito lá, a pasta `terceiros/` e o `[patch.crates-io]` saem.
3. **Criar a pasta de `--pasta` quando ela não existe**, ou dizer isso com clareza. Hoje o erro é "No such file or directory" (`crates/motor/src/destino.rs`).
4. **Rolar pelo teclado as listas do diálogo de remover** (`crates/tela/src/dialogos.rs`). Cada uma mostra quatro linhas e só rola com o mouse.
5. **Perguntar antes em `correnteza remover --apagar-arquivos`** quando há arquivo escolhido que já estava na pasta, com uma opção para não perguntar.
6. **Tratar `SIGTERM` como o Ctrl-C** no `correnteza`, para um `kill` comum não custar a conferência de tudo.
7. **Fontes para chinês, japonês e coreano** na janela, a partir das fontes do sistema.
8. **Subir o limite de arquivos abertos** na partida da janela e da linha de comando, para torrent com centenas de arquivos não ficar "com erro".
9. **Trocar a porta sorteada quando ela já está ocupada**, em vez de falhar ao abrir.
10. **Fila que pula torrent sem pares** há alguns minutos, sem ficar pausando e retomando os outros. O motivo de não ter entrado está em `docs/decisoes.md`.
