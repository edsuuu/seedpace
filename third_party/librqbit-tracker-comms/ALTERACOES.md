# Alterações nesta cópia

Origem: `librqbit-tracker-comms` 9.1.0, publicada no crates.io, do repositório <https://github.com/ikatson/rqbit>. Licença Apache-2.0, em `LICENSE`.

Mudaram `src/tracker_comms.rs`, `src/tracker_comms_udp.rs` e a feature `rt` do tokio em `Cargo.toml`. O resto é igual ao publicado.

## O que mudou

- A resposta do tracker HTTP é lida em partes, até 1 MiB. Passou disso, o pedido falha.
- Cada pedido tem prazo de 30 segundos, da conexão até o último byte.
- O tracker HTTP não é chamado de novo em menos de 1 segundo (o original já fazia o mesmo no UDP, com 5).
- Cada tracker, HTTP ou UDP, entrega no máximo 1.000 endereços distintos a cada 10 minutos. Endereço repetido dentro da janela é descartado sem gastar cota: a sessão já o conhece.
- Uma sessão aberta dentro de `ONLY_LOOPBACK.scope(true, ..)` só chama tracker com endereço `127.0.0.0/8` escrito na URL, sem proxy nem redirecionamento, e só entrega pares dessa faixa. O soquete do tracker UDP escuta em `127.0.0.1`. É o que `--local-only` usa.

Depois da falha, a espera e a nova tentativa são as do código original. Os outros trackers do torrent não são afetados.

## Motivo

O original lê a resposta com `response.bytes().await`, sem teto, num cliente sem prazo. Quem controla um tracker citado no `.torrent` consegue encher a memória do programa ou prender o pedido para sempre. Medido em 23/12/2026: o original leu inteira uma resposta de 256 MiB.

O teto por resposta não basta: a sessão guarda todo endereço novo que recebe (`PeerStates`). Medido em 23/12/2026 com um tracker que manda 170 mil endereços inventados por resposta, sempre abaixo de 1 MiB: o processo passou de 21 MiB para 2,7 GiB em 20 segundos. Com a cota, chegou a 33 MiB.

Medido no mesmo dia com um tracker que responde `interval 0`: 4.270 pedidos em 5 segundos. O teste é `tracker_asking_for_haste_is_not_called_nonstop`, em `crates/engine/tests/hostile.rs`.

A janela reabre porque a sessão descarta o par cujo recuo se esgotou e conta com o tracker para trazê-lo de volta. A cota é por tracker: um `.torrent` com centenas de trackers hostis ainda soma. PEX e DHT são outros caminhos de endereços e não passam por aqui.

O modo só loopback existe porque a librqbit só deixa desligar todos os trackers ou nenhum, e porque ela conecta nos pares de um magnet sem olhar a própria lista de permitidos. Sem ele, um `.torrent` aberto com `--local-only` anunciava o endereço da pessoa ao tracker público. Os testes são `tracker_outside_127_0_0_1_is_not_called`, em `crates/engine/tests/local_only.rs`, e `local_only_drops_outside_peers_from_the_tracker_or_from_another_peer`, em `crates/engine/src/rqbit.rs`.

Os testes da cota e do teto são `hostile_tracker_is_cut_off_and_the_torrent_completes_through_the_good_one`, em `crates/engine/tests/steady.rs`, e os dois de `crates/cli/tests/hostile.rs`. A reabertura da janela de 10 minutos não tem teste.

## Para o `NOTICE`

> Este produto inclui uma cópia alterada de librqbit-tracker-comms 9.1.0 (Apache-2.0), do projeto rqbit. A alteração limita o tamanho e o tempo da resposta do tracker HTTP e quantos endereços cada tracker entrega, e acrescenta um modo que só fala com esta máquina. Detalhes em `third_party/librqbit-tracker-comms/ALTERACOES.md`.

## Ao subir a versão da librqbit

Copie de novo o código publicado na versão nova e aplique o diff abaixo. Quando o projeto original aceitar a correção, apague esta pasta e a entrada em `[patch.crates-io]`. A correção ainda não foi enviada a ele.

## Diff

```diff
--- a/Cargo.toml
+++ b/Cargo.toml
@@ -86,6 +86,7 @@
 
 [dependencies.tokio]
 version = "1"
+features = ["rt"]
 
 [dependencies.tokio-util]
 version = "0.7"
--- a/src/tracker_comms.rs
+++ b/src/tracker_comms.rs
@@ -1,9 +1,17 @@
+// Changed by the Seedpace project from librqbit-tracker-comms 9.1.0: the HTTP tracker response has a size cap,
+// each request has a deadline, the announce interval has a floor, each tracker has a quota of peer addresses and
+// a session can be kept inside this machine (ONLY_LOOPBACK). See ALTERACOES.md.
+
 use std::collections::HashSet;
+use std::net::Ipv4Addr;
 use std::net::SocketAddr;
 use std::net::SocketAddrV4;
 use std::net::SocketAddrV6;
 use std::sync::Arc;
+use std::sync::Mutex;
+use std::sync::PoisonError;
 use std::time::Duration;
+use std::time::Instant;
 
 use anyhow::Context;
 use anyhow::bail;
@@ -19,6 +27,7 @@
 use tracing::debug_span;
 use tracing::trace;
 use tracing::trace_span;
+use tracing::warn;
 use url::Url;
 
 use crate::tracker_comms_http;
@@ -35,6 +44,7 @@
     // This MUST be set as trackers don't work with 0 port.
     announce_port: u16,
     reqwest_client: reqwest::Client,
+    only_loopback: bool,
     key: u32,
 }
 
@@ -82,6 +92,61 @@
 
 type Sender = tokio::sync::mpsc::Sender<SocketAddr>;
 
+tokio::task_local! {
+    /// Open the session inside `ONLY_LOOPBACK.scope(true, ..)` and it only calls trackers whose URL has a
+    /// 127.0.0.0/8 address, and only takes peers in that range. Read once, by `UdpTrackerClient::new`:
+    /// the session has no option for it, and each session keeps its own client.
+    pub static ONLY_LOOPBACK: bool;
+}
+
+// The address has to be written in the URL: resolving a name, even "localhost", could already leave the machine.
+fn is_loopback(tracker: &Url) -> bool {
+    tracker
+        .host_str()
+        .and_then(|host| host.parse::<Ipv4Addr>().ok())
+        .is_some_and(|ip| ip.is_loopback())
+}
+
+// A redirect or the proxy of the system would take the request out of the machine.
+fn loopback_http_client() -> Option<reqwest::Client> {
+    reqwest::Client::builder()
+        .no_proxy()
+        .redirect(reqwest::redirect::Policy::none())
+        .build()
+        .inspect_err(|e| warn!("error building the loopback HTTP client: {e:#}"))
+        .ok()
+}
+
+const HTTP_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
+const MAX_HTTP_RESPONSE_BYTES: usize = 1 << 20;
+const MAX_PEERS_PER_WINDOW: usize = 1_000;
+const PEER_WINDOW: Duration = Duration::from_secs(600);
+
+// The session keeps every new address it is given, so a tracker that invents addresses grows the process
+// without end. Repeated addresses are free; the window reopens because the session may drop a dead peer
+// and count on the tracker to bring it back. The quota is per tracker: many hostile ones still add up.
+struct Quota {
+    since: Instant,
+    sent: HashSet<SocketAddr>,
+}
+
+impl Quota {
+    fn new() -> Mutex<Self> {
+        Mutex::new(Self {
+            since: Instant::now(),
+            sent: HashSet::new(),
+        })
+    }
+
+    fn admit(&mut self, peer: SocketAddr) -> bool {
+        if self.since.elapsed() >= PEER_WINDOW {
+            self.since = Instant::now();
+            self.sent.clear();
+        }
+        self.sent.len() < MAX_PEERS_PER_WINDOW && self.sent.insert(peer)
+    }
+}
+
 enum SupportedTracker {
     Udp(Url),
     Http(Url),
@@ -150,8 +215,20 @@
         reqwest_client: reqwest::Client,
         udp_client: UdpTrackerClient,
     ) -> Option<BoxStream<'static, SocketAddr>> {
+        let only_loopback = udp_client.only_loopback();
+        let reqwest_client = match only_loopback {
+            true => loopback_http_client()?,
+            false => reqwest_client,
+        };
         let trackers = trackers
             .into_iter()
+            .filter(|t| {
+                let allowed = !only_loopback || is_loopback(t);
+                if !allowed {
+                    warn!(host = ?t.host_str(), "only loopback: tracker not called");
+                }
+                allowed
+            })
             .filter_map(|t| match t.scheme() {
                 "http" | "https" => Some(SupportedTracker::Http(t)),
                 "udp" => Some(SupportedTracker::Udp(t)),
@@ -180,6 +257,7 @@
                 tx,
                 announce_port,
                 reqwest_client,
+                only_loopback,
                 key: rand::random(),
             });
             let mut futures = FuturesUnordered::new();
@@ -205,6 +283,24 @@
         Some(s.boxed())
     }
 
+    async fn send_peers(
+        &self,
+        quota: &Mutex<Quota>,
+        peers: impl Iterator<Item = SocketAddr>,
+    ) -> anyhow::Result<()> {
+        let peers = peers.filter(|peer| !self.only_loopback || peer.ip().is_loopback());
+        for peer in peers {
+            let admitted = quota
+                .lock()
+                .unwrap_or_else(PoisonError::into_inner)
+                .admit(peer);
+            if admitted {
+                self.tx.send(peer).await.context("rx closed")?;
+            }
+        }
+        Ok(())
+    }
+
     fn add_tracker(
         &self,
         url: SupportedTracker,
@@ -238,9 +334,10 @@
     async fn task_single_tracker_monitor_http(&self, tracker_url: Url) -> anyhow::Result<()> {
         trace!(url=%tracker_url, "starting monitor");
         let mut event = Some(tracker_comms_http::TrackerRequestEvent::Started);
+        let quota = Quota::new();
 
         loop {
-            let interval = (|| self.tracker_one_request_http(&tracker_url, event))
+            let interval = (|| self.tracker_one_request_http(&tracker_url, event, &quota))
                 .retry(
                     ExponentialBuilder::new()
                         .without_max_times()
@@ -264,6 +361,7 @@
         &self,
         tracker_url: &Url,
         event: Option<tracker_comms_http::TrackerRequestEvent>,
+        quota: &Mutex<Quota>,
     ) -> anyhow::Result<Duration> {
         let stats = self.stats.get();
         let request = tracker_comms_http::TrackerRequest {
@@ -290,11 +388,23 @@
         }
         url.set_query(Some(&queries));
 
-        let response: reqwest::Response = self.reqwest_client.get(url).send().await?;
+        // The timeout covers everything up to the last byte of the body.
+        let mut response: reqwest::Response = self
+            .reqwest_client
+            .get(url)
+            .timeout(HTTP_REQUEST_TIMEOUT)
+            .send()
+            .await?;
         if !response.status().is_success() {
             anyhow::bail!("tracker responded with {:?}", response.status());
         }
-        let bytes = response.bytes().await?;
+        let mut bytes = Vec::new();
+        while let Some(chunk) = response.chunk().await? {
+            if bytes.len() + chunk.len() > MAX_HTTP_RESPONSE_BYTES {
+                bail!("tracker response is larger than {MAX_HTTP_RESPONSE_BYTES} bytes");
+            }
+            bytes.extend_from_slice(&chunk);
+        }
         if let Ok((error, _)) =
             bencode::from_bytes_with_rest::<tracker_comms_http::TrackerError>(&bytes)
         {
@@ -310,11 +420,10 @@
             })?
             .0;
 
-        for peer in response.iter_peers() {
-            self.tx.send(peer).await?;
-        }
+        self.send_peers(quota, response.iter_peers()).await?;
+        // A zero interval would have this task calling the tracker in a busy loop.
         Ok(Duration::from_secs(
-            response.min_interval.unwrap_or(response.interval),
+            response.min_interval.unwrap_or(response.interval).max(1),
         ))
     }
 
@@ -331,6 +440,7 @@
             url.port().context("missing port")?,
         );
 
+        let quota = Quota::new();
         let mut sleep_interval: Option<Duration> = None;
         let mut prev_addrs: Option<UdpTrackerResolveResult> = None;
         loop {
@@ -361,7 +471,7 @@
             match addrs {
                 UdpTrackerResolveResult::One(addr) => {
                     match self
-                        .tracker_one_request_udp(addr, &client)
+                        .tracker_one_request_udp(addr, &client, &quota)
                         .instrument(trace_span!("udp request", ?addr))
                         .await
                     {
@@ -373,9 +483,9 @@
                 }
                 UdpTrackerResolveResult::Two(v4, v6) => {
                     let (r4, r6) = tokio::join!(
-                        self.tracker_one_request_udp(v4.into(), &client)
+                        self.tracker_one_request_udp(v4.into(), &client, &quota)
                             .instrument(trace_span!("udp request", addr=?v4)),
-                        self.tracker_one_request_udp(v6.into(), &client)
+                        self.tracker_one_request_udp(v6.into(), &client, &quota)
                             .instrument(trace_span!("udp request", addr=?v6))
                     );
                     sleep_interval = Some(
@@ -393,6 +503,7 @@
         &self,
         addr: SocketAddr,
         client: &UdpTrackerClient,
+        quota: &Mutex<Quota>,
     ) -> anyhow::Result<Duration> {
         use tracker_comms_udp::*;
 
@@ -422,9 +533,7 @@
         match client.announce(addr, request).await {
             Ok(response) => {
                 trace!(len = response.addrs.len(), "received announce response");
-                for addr in response.addrs {
-                    self.tx.send(addr).await.context("rx closed")?;
-                }
+                self.send_peers(quota, response.addrs.into_iter()).await?;
                 let sleep = response.interval.max(5);
                 let sleep = Duration::from_secs(sleep as u64);
                 Ok(sleep)
--- a/src/tracker_comms_udp.rs
+++ b/src/tracker_comms_udp.rs
@@ -1,3 +1,5 @@
+// Changed by the Seedpace project from librqbit-tracker-comms 9.1.0: see ONLY_LOOPBACK and ALTERACOES.md.
+
 use std::{
     collections::{HashMap, hash_map::Entry},
     ffi::CStr,
@@ -250,6 +252,7 @@
 #[derive(Clone)]
 pub struct UdpTrackerClient {
     state: Arc<ClientShared>,
+    only_loopback: bool,
 }
 
 struct TransactionIdGuard<'a> {
@@ -269,7 +272,12 @@
         cancel_token: CancellationToken,
         bind_device: Option<&BindDevice>,
     ) -> anyhow::Result<Self> {
-        let addr = SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0);
+        let only_loopback = crate::ONLY_LOOPBACK.try_get().unwrap_or(false);
+        let ip = match only_loopback {
+            true => IpAddr::V4(Ipv4Addr::LOCALHOST),
+            false => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
+        };
+        let addr = SocketAddr::new(ip, 0);
         let sock = UdpSocket::bind_udp(
             addr,
             librqbit_dualstack_sockets::BindOpts {
@@ -284,6 +292,7 @@
                 sock,
                 locked: RwLock::new(Default::default()),
             }),
+            only_loopback,
         };
 
         spawn_with_cancel(debug_span!("udp_tracker"), "udp_tracker", cancel_token, {
@@ -294,6 +303,10 @@
         Ok(client)
     }
 
+    pub(crate) fn only_loopback(&self) -> bool {
+        self.only_loopback
+    }
+
     async fn run(self) -> anyhow::Result<()> {
         let mut buf = [0u8; 16384];
         loop {
```
