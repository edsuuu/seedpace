// Protótipo descartável: mede o que a librqbit 9.1.0 entrega, só em 127.0.0.1.
use std::{collections::HashSet, net::SocketAddr, num::NonZeroU32, path::Path, time::{Duration, Instant}};
use librqbit::{api::Api, AddTorrent, AddTorrentOptions, AddTorrentResponse, CreateTorrentOptions, ListenerMode, ListenerOptions,
    Session, SessionOptions, SessionPersistenceConfig};

fn opts(port: u16, persist: Option<&Path>) -> SessionOptions {
    SessionOptions {
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        ipv4_only: true,
        fastresume: persist.is_some(),
        persistence: persist.map(|p| SessionPersistenceConfig::Json { folder: Some(p.to_owned()) }),
        listen: Some(ListenerOptions {
            mode: ListenerMode::TcpOnly,
            listen_addr: SocketAddr::from(([127, 0, 0, 1], port)),
            enable_upnp_port_forwarding: false,
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let root = std::env::args().nth(1).expect("pasta temporária");
    let root = Path::new(&root);
    let semente = root.join("semente/conteudo-livre");
    std::fs::create_dir_all(&semente)?;
    // 3 arquivos: 24 MiB, 4 MiB, 12 MiB, bytes pseudoaleatórios.
    for (i, mib) in [24usize, 4, 12].iter().enumerate() {
        let mut v = vec![0u8; mib << 20];
        let mut x = 0x9E3779B97F4A7C15u64 ^ i as u64;
        for b in v.iter_mut() { x ^= x << 13; x ^= x >> 7; x ^= x << 17; *b = x as u8; }
        std::fs::write(semente.join(format!("parte-{i}.bin")), v)?;
    }

    // A: semeia
    let a = Session::new_with_opts(root.join("semente"), opts(4251, None)).await?;
    let (criado, ha) = a.create_and_serve_torrent(&semente, CreateTorrentOptions { name: None, trackers: vec![], piece_length: Some(1 << 18) }).await.map_err(|e| anyhow::anyhow!("{e:?}"))?;
    ha.wait_until_initialized().await?;
    let bytes = criado.as_bytes()?;
    let magnet = criado.as_magnet().to_string();
    println!("[criar] ok hash={} magnet={} semeador={:?}", criado.info_hash().as_string(), magnet, ha.stats().state);

    let peer: SocketAddr = "127.0.0.1:4251".parse()?;
    let persist = root.join("estado-b");
    let saida_b = root.join("baixa-b");

    // B: lista sem iniciar
    let b = Session::new_with_opts(saida_b.clone(), opts(4252, Some(&persist))).await?;
    match b.add_torrent(AddTorrent::from_bytes(bytes.clone()), Some(AddTorrentOptions { list_only: true, ..Default::default() })).await? {
        AddTorrentResponse::ListOnly(l) => {
            let arquivos: Vec<_> = l.info.iter_file_details().map(|f| (f.filename.to_string(), f.len)).collect();
            println!("[listar] ok arquivos={arquivos:?}");
        }
        _ => anyhow::bail!("list_only não listou"),
    }

    // B: adiciona parado, só arquivos 0 e 2
    let hb = b.add_torrent(AddTorrent::from_bytes(bytes.clone()), Some(AddTorrentOptions {
        paused: true, only_files: Some(vec![0, 2]), initial_peers: Some(vec![peer]), overwrite: true, ..Default::default()
    })).await?.into_handle().unwrap();
    hb.wait_until_initialized().await.ok();
    println!("[parado] estado={:?} only_files={:?}", hb.stats().state, hb.only_files());

    // limite global 2 MiB/s e mede
    b.ratelimits.set_download_bps(NonZeroU32::new(2 << 20));
    b.unpause(&hb).await?;
    let t0 = Instant::now();
    tokio::time::sleep(Duration::from_secs(4)).await;
    let s = hb.stats();
    let mbps = s.progress_bytes as f64 / t0.elapsed().as_secs_f64() / (1 << 20) as f64;
    println!("[limite] 2 MiB/s pedido, medido {mbps:.2} MiB/s; estado={:?} eta={:?} vel={:?}", s.state, s.live.as_ref().and_then(|l| l.time_remaining.as_ref().map(|d| d.to_string())), s.live.as_ref().map(|l| l.download_speed.to_string()));

    // pausa
    b.pause(&hb).await?;
    let p1 = hb.stats().progress_bytes;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let s = hb.stats();
    println!("[pausa] estado={:?} avançou_parado={}", s.state, s.progress_bytes - p1);

    // mapa de pedaços (só com torrent ativo)
    let api = Api::new(b.clone(), None);
    println!("[mapa pausado] {:?}", api.api_dump_haves(hb.id().into()).map(|(bf, n)| (bf.count_ones(), n)).map_err(|e| format!("{e:?}")));

    // queda: para a sessão no meio e reabre com o mesmo estado
    b.unpause(&hb).await?;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let antes = hb.stats().progress_bytes;
    println!("[mapa ativo] {:?}", api.api_dump_haves(hb.id().into()).map(|(bf, n)| (bf.count_ones(), n)).map_err(|e| format!("{e:?}")));
    drop(api);
    b.stop().await;
    drop(hb); drop(b);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let b = Session::new_with_opts(saida_b.clone(), opts(4252, Some(&persist))).await?;
    let restaurados: Vec<_> = b.with_torrents(|it| it.map(|(id, h)| (id, h.clone())).collect());
    println!("[retomada] torrents restaurados={}", restaurados.len());
    let hb = restaurados.into_iter().next().map(|(_, h)| h).ok_or_else(|| anyhow::anyhow!("nada restaurado"))?;
    hb.wait_until_initialized().await.ok();
    let s = hb.stats();
    println!("[retomada] estado={:?} antes={} depois={} only_files={:?}", s.state, antes, s.progress_bytes, hb.only_files());
    b.ratelimits.set_download_bps(None);
    // a sessão restaurada não tem initial_peers nem tracker: confere se ainda acha o semeador
    let ok = tokio::time::timeout(Duration::from_secs(20), hb.wait_until_completed()).await;
    println!("[retomada] concluiu_sozinho={}", ok.is_ok());
    let s = hb.stats();
    println!("[seleção] finished={} progresso={} total={} por_arquivo={:?}", s.finished, s.progress_bytes, s.total_bytes, s.file_progress);

    // muda a seleção para tudo
    if ok.is_ok() {
        b.update_only_files(&hb, &HashSet::from([0, 1, 2])).await?;
        let ok2 = tokio::time::timeout(Duration::from_secs(20), hb.wait_until_completed()).await;
        let s = hb.stats();
        println!("[reseleção] concluiu={} por_arquivo={:?} estado={:?}", ok2.is_ok(), s.file_progress, s.state);
    }
    let sa = ha.stats();
    println!("[ratio] semeador enviou={} total={} ratio={:.2}", sa.uploaded_bytes, sa.total_bytes, sa.uploaded_bytes as f64 / sa.total_bytes as f64);

    // C: magnet sem DHT, só com peer inicial
    let c = Session::new_with_opts(root.join("baixa-c"), opts(4253, None)).await?;
    let t = Instant::now();
    let r = tokio::time::timeout(Duration::from_secs(30), c.add_torrent(AddTorrent::from_url(&magnet), Some(AddTorrentOptions { initial_peers: Some(vec![peer]), overwrite: true, ..Default::default() }))).await;
    match r {
        Ok(Ok(resp)) => {
            let hc = resp.into_handle().unwrap();
            let fim = tokio::time::timeout(Duration::from_secs(30), hc.wait_until_completed()).await;
            println!("[magnet] metadados+download ok={} em {:?} nome={:?}", fim.is_ok(), t.elapsed(), hc.name());
            let igual = (0..3).all(|i| std::fs::read(root.join(format!("baixa-c/conteudo-livre/parte-{i}.bin"))).ok() == std::fs::read(semente.join(format!("parte-{i}.bin"))).ok());
            println!("[integridade] arquivos de C iguais aos da semente={igual}");
            // apagar com arquivos
            c.delete(hc.id().into(), true).await?;
            println!("[apagar] pasta existe depois={}", root.join("baixa-c/conteudo-livre/parte-0.bin").exists());
        }
        other => println!("[magnet] falhou: {:?}", other.map(|r| r.map(|_| ()).map_err(|e| e.to_string()))),
    }

    // torrent malicioso: caminho com ..
    let mal = b"d4:infod5:filesld6:lengthi1e4:pathl2:..8:fora.txteee4:name1:x12:piece lengthi16384e6:pieces20:aaaaaaaaaaaaaaaaaaaaee".to_vec();
    let r = c.add_torrent(AddTorrent::from_bytes(mal), Some(AddTorrentOptions { list_only: true, ..Default::default() })).await;
    println!("[travessia] recusado={} erro={:?}", r.is_err(), r.err().map(|e| e.to_string()));

    a.stop().await; b.stop().await; c.stop().await;
    Ok(())
}
