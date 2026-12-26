// Local mock "WeChat Pay platform" signing sidecar for the load test.
// It only signs mock notification payloads with the built-in mock test key from
// e2e/mock-wechat-notify.mjs; it never contacts any external host.
import http from 'node:http';
import { buildMockNotifyRequest } from '/workspace/hope_rust_traeteam_1220-u6j2la5u/e2e/mock-wechat-notify.mjs';

const port = Number(process.env.SIGN_PORT || 18501);

const server = http.createServer((req, res) => {
  if (req.method === 'GET') {
    res.writeHead(200, { 'content-type': 'text/plain' });
    res.end('sign-sidecar-ok');
    return;
  }
  let data = '';
  req.on('data', (chunk) => { data += chunk; });
  req.on('end', () => {
    try {
      const { outTradeNo, transactionId, amountCents } = JSON.parse(data);
      const r = buildMockNotifyRequest({ outTradeNo, transactionId, amountCents });
      const out = JSON.stringify({
        transactionId: r.transactionId,
        rawBody: r.rawBody,
        headers: r.headers,
      });
      res.writeHead(200, { 'content-type': 'application/json', 'content-length': Buffer.byteLength(out) });
      res.end(out);
    } catch (err) {
      const out = JSON.stringify({ error: String(err) });
      res.writeHead(400, { 'content-type': 'application/json' });
      res.end(out);
    }
  });
});
server.keepAliveTimeout = 65000;
server.headersTimeout = 70000;
server.listen(port, '127.0.0.1', () => {
  console.log(`sign sidecar listening on 127.0.0.1:${port}`);
});
