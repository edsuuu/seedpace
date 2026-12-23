// Protótipo descartável: retomada depois de fechar a sessão, com tracker HTTP próprio em 127.0.0.1.
use std::{collections::HashMap, io::{Read, Write}, net::{SocketAddr, TcpListener}, path::Path, sync::{Arc, Mutex}, time::Duration};
use librqbit::{AddTorrent, AddTorrentOptions, CreateTorrentOptions, ListenerMode, ListenerOptions, Session, SessionOptions, SessionPersistenceConfig};

fn tracker(porta: u16) {
    let l = TcpListener::bind(("127.0.0.1", porta)).unwrap();
    let pares: Arc<Mutex<HashMap<String, Vec<u16>>>> = Default::default();
    std::thread::spawn(move || for s in l.incoming() {
        let Ok(mut s) = s else { continue };
        let mut buf = [0u8; 4096];
        let n = s.read(&mut buf).unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]).to_string();
        let q = req.split_whitespace().nth(1).unwrap_or("").split('?').nth(1).unwrap_or("").to_string();
        let campo = |k: &str| q.split('&').find_map(|p| p.strip_prefix(&format!("{k}="))).unwrap_or("").to_string();
        let porta: u16 = campo("port").parse().unwrap_or(0);
        eprintln!("[req] port={porta} ih={} resto={}", campo("info_hash").to_lowercase(), q.len());
        let mut m = pares.lock().unwrap();
        let v = m.entry(campo("info_hash").to_lowercase()).or_default();
        if porta != 0 && !v.contains(&porta) { v.push(porta) }
        let mut corpo = format!("d8:intervali2e5:peers{}:", v.len() * 6).into_bytes();
        for p in v.iter() { corpo.extend([127, 0, 0, 1]); corpo.extend(p.to_be_bytes()); }
        corpo.push(b'e');
        let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", corpo.len()).as_bytes());
        let _ = s.write_all(&corpo);
    });
}

fn opts(port: u16, persist: Option<&Path>) -> SessionOptions {
    SessionOptions {
        dht: None, disable_local_service_discovery: true, ipv4_only: true,
        fastresume: persist.is_some(),
        persistence: persist.map(|p| SessionPersistenceConfig::Json { folder: Some(p.to_owned()) }),
        listen: Some(ListenerOptions { mode: ListenerMode::TcpOnly, listen_addr: SocketAddr::from(([127, 0, 0, 1], port)), enable_upnp_port_forwarding: false, announce_port: Some(port), ..Default::default() }),
        ..Default::default()
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let root = std::env::args().nth(1).unwrap();
    let root = Path::new(&root);
    let semente = root.join("semente/conteudo-livre");
    tracker(4255);
    let url = "http://127.0.0.1:4255/announce".to_string();
    let a = Session::new_with_opts(root.join("semente"), opts(4254, None)).await?;
    let (criado, ha) = a.create_and_serve_torrent(&semente, CreateTorrentOptions { name: None, trackers: vec![url.clone()], piece_length: Some(1 << 18) }).await.map_err(|e| anyhow::anyhow!("{e:?}"))?;
    ha.wait_until_initialized().await?;
    let bytes = criado.as_bytes()?;
    let persist = root.join("estado-d");
    let b = Session::new_with_opts(root.join("baixa-d"), opts(4256, Some(&persist))).await?;
    b.ratelimits.set_download_bps(std::num::NonZeroU32::new(2 << 20));
    let hb = b.add_torrent(AddTorrent::from_bytes(bytes), Some(AddTorrentOptions { overwrite: true, force_tracker_interval: Some(Duration::from_secs(2)), ..Default::default() })).await?.into_handle().unwrap();
    let fase = std::env::args().nth(2).unwrap_or_default();
    if fase == "2" {
        hb.wait_until_initialized().await.ok();
        let ao_abrir = hb.stats().progress_bytes;
        b.ratelimits.set_download_bps(None);
        let ok = tokio::time::timeout(Duration::from_secs(30), hb.wait_until_completed()).await.is_ok();
        let igual = (0..3).all(|i| std::fs::read(root.join(format!("baixa-d/conteudo-livre/parte-{i}.bin"))).ok() == std::fs::read(semente.join(format!("parte-{i}.bin"))).ok());
        println!("[queda] ao_reabrir={ao_abrir} concluiu={ok} arquivos_iguais={igual}");
        return Ok(());
    }
    tokio::time::sleep(Duration::from_secs(6)).await;
    let antes = hb.stats().progress_bytes;
    if fase == "1" { println!("[queda] abortando com {antes} bytes"); std::process::abort(); }
    println!("[tracker] sem peer inicial, baixou {antes} bytes em 6 s via tracker local");
    b.stop().await; drop(hb); drop(b);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let b = Session::new_with_opts(root.join("baixa-d"), opts(4256, Some(&persist))).await?;
    let hb = b.with_torrents(|it| it.map(|(_, h)| h.clone()).next()).ok_or_else(|| anyhow::anyhow!("nada restaurado"))?;
    hb.wait_until_initialized().await.ok();
    let depois = hb.stats().progress_bytes;
    let ok = tokio::time::timeout(Duration::from_secs(30), hb.wait_until_completed()).await.is_ok();
    let igual = (0..3).all(|i| std::fs::read(root.join(format!("baixa-d/conteudo-livre/parte-{i}.bin"))).ok() == std::fs::read(semente.join(format!("parte-{i}.bin"))).ok());
    println!("[retomada+tracker] antes={antes} ao_reabrir={depois} concluiu={ok} arquivos_iguais={igual} estado={:?} ratio_semeador={:.2}", hb.stats().state, ha.stats().uploaded_bytes as f64 / ha.stats().total_bytes as f64);
    a.stop().await; b.stop().await;
    Ok(())
}
