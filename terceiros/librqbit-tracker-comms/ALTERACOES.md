# Alterações nesta cópia

Origem: `librqbit-tracker-comms` 9.1.0, publicada no crates.io, do repositório <https://github.com/ikatson/rqbit>. Licença Apache-2.0, em `LICENSE`.

Só `src/tracker_comms.rs` mudou. O resto é igual ao publicado.

## O que mudou

- A resposta do tracker HTTP é lida em partes, até 1 MiB. Passou disso, o pedido falha.
- Cada pedido tem prazo de 30 segundos, da conexão até o último byte.

Depois da falha, a espera e a nova tentativa são as do código original. Os outros trackers do torrent não são afetados.

## Motivo

O original lê a resposta com `response.bytes().await`, sem teto, num cliente sem prazo. Quem controla um tracker citado no `.torrent` consegue encher a memória do programa ou prender o pedido para sempre. Medido em 23/12/2026: o original leu inteira uma resposta de 256 MiB.

O teste é `tracker_hostil_e_cortado_e_o_torrent_conclui_pelo_bom`, em `crates/motor/tests/regime.rs`.

## Para o `NOTICE`

> Este produto inclui uma cópia alterada de librqbit-tracker-comms 9.1.0 (Apache-2.0), do projeto rqbit. A alteração limita o tamanho e o tempo da resposta do tracker HTTP. Detalhes em `terceiros/librqbit-tracker-comms/ALTERACOES.md`.

## Ao subir a versão da librqbit

Copie de novo o código publicado na versão nova e aplique o diff abaixo. Quando o projeto original aceitar a correção, apague esta pasta e a entrada em `[patch.crates-io]`. A correção ainda não foi enviada a ele.

## Diff

```diff
--- a/src/tracker_comms.rs
+++ b/src/tracker_comms.rs
@@ -1,3 +1,6 @@
+// Changed by the Correnteza project from librqbit-tracker-comms 9.1.0: the HTTP tracker response has a size cap
+// and each request has a deadline. See ALTERACOES.md.
+
 use std::collections::HashSet;
 use std::net::SocketAddr;
 use std::net::SocketAddrV4;
@@ -82,6 +85,9 @@
 
 type Sender = tokio::sync::mpsc::Sender<SocketAddr>;
 
+const HTTP_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
+const MAX_HTTP_RESPONSE_BYTES: usize = 1 << 20;
+
 enum SupportedTracker {
     Udp(Url),
     Http(Url),
@@ -290,11 +296,23 @@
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
```
