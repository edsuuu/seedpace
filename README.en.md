# Seedpace

A desktop torrent client written entirely in Rust. Each torrent shows what it is doing and which pieces have arrived. The same engine runs in the window and in the terminal. The interface is in Brazilian Portuguese only.

[Português](README.md)

## Build

Requires [Rust](https://rustup.rs) 1.97.1 or newer.

```sh
git clone https://github.com/edsuuu/seedpace
cd seedpace
cargo build --release --locked   # target/release/seedpace-app (window) and seedpace (CLI)
```

## Try it offline

```sh
cargo run --release --locked -p seedpace-engine --example demo    # local tracker and seeder, leave it running

# in another terminal
mkdir -p target/demo/baixado
./target/release/seedpace --state target/demo/cli --local-only 4252 \
    download target/demo/fotos-da-serra.torrent --dir target/demo/baixado --exit-when-done
```

`--local-only` keeps all traffic on `127.0.0.1`: no DHT, LSD or UPnP, trackers at any other address are not called, and outside peers are dropped. Commands and exit codes are in [docs/cli.md](docs/cli.md) (Portuguese).

## Known limits

- Developed on macOS (Apple Silicon), where the suite runs and the window is opened. On Windows and Linux, CI builds and passes the tests ([run 51894667447](https://github.com/edsuuu/seedpace/actions/runs/51894667447)), but nobody has opened the window. Windows runs fewer tests: those for symlinks, permissions and the open-file limit are Unix only.
- Tested only on `127.0.0.1`, never on public trackers or DHT.
- No protocol encryption (MSE), no v2-only torrents, no per-torrent speed limit, no `.torrent` by URL.
- After a crash or `kill`, every torrent is fully rechecked.
- A torrent with no peers keeps its queue slot.
- Every file of every torrent stays open. The app asks for the system maximum, so only a torrent with more files than that fails with "Too many open files" (not tested at the maximum).
- A file deleted or truncated while the app is closed is noticed on start. Content changed without changing the size is not, until "Verificar de novo" (recheck). Either way, an edited file counts as a bad piece and is downloaded over without asking: to edit it, copy the file or remove the torrent from the list first.
- If the saved piece map gets corrupted, a torrent may show the wrong state until rechecked. If the list, its backup and `session.json` break together, the app opens empty; downloaded files stay.
- Each tracker yields at most 1,000 new peer addresses per 10 minutes. The cap is per tracker, and peers from PEX or DHT are not capped; neither case was measured.
- State saved under the old name (Correnteza) is not read, and is left untouched. Pointing `--state` at the old folder brings the torrents back stopped, without settings, queue order, uploaded totals or magnets still waiting for metadata.
- `--dir` must point to an existing folder.
- Removing with files also deletes selected files that were already there. The window lists them first; the CLI does not ask.
- RUSTSEC-2026-0293 (`ringbuf` 0.4.8, pulled in by `librqbit`) is ignored in [deny.toml](deny.toml): no fixed version fits `librqbit` 9.1.0, and the crate is only used by uTP code that Seedpace does not enable.
- CJK names show as boxes. Screen readers have not been tried by ear. No installer or signed binaries.

The full list is in the [Portuguese README](README.md#limites-conhecidos).

## License

[Apache-2.0](LICENSE). See [NOTICE](NOTICE) and [licencas-terceiros.md](licencas-terceiros.md).
