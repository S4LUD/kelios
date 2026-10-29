// Local HTTP artifact contract, not a mock of Kelios. No sign-in/provider
// mock search was possible; these cases model HTTP range/content semantics.
const http = require('http');
const fixture = Buffer.from('Kelios download fixture.');
http.createServer((req, res) => {
  const path = new URL(req.url, 'http://localhost').pathname;
  const body=path==='/part-a'?fixture.subarray(0,10):path==='/part-b'?fixture.subarray(10):fixture;
  res.on('finish',()=>console.log(JSON.stringify({path,range:req.headers.range||null,status:res.statusCode})));
  if (path === '/missing') {res.writeHead(404); return res.end('missing');}
  if (path === '/error') {res.writeHead(503); return res.end('<html>unavailable</html>');}
  if (path === '/slow') {
    const timer = setTimeout(() => {res.writeHead(200, {'Content-Length':body.length}); res.end(body);}, 5000);
    res.on('close', () => clearTimeout(timer)); return;
  }
  if (!['/file', '/ignore-range', '/corrupt', '/bad-range', '/oversize','/part-a','/part-b'].includes(path)) {res.writeHead(501); return res.end();}
  if (path === '/oversize') {res.writeHead(200, {'Content-Length':999999999}); return res.end(body);}
  if (path === '/corrupt') {res.writeHead(200, {'Content-Length':body.length}); return res.end(Buffer.alloc(body.length, 0));}
  const match = /^bytes=(\d+)-$/.exec(req.headers.range || '');
  if (match && path !== '/ignore-range') {
    const start = Number(match[1]);
    if (start >= body.length) {res.writeHead(416, {'Content-Range':`bytes */${body.length}`}); return res.end();}
    const payload = body.subarray(start);
    res.writeHead(206, {'Content-Length':payload.length, 'Content-Range':`bytes ${path === '/bad-range' ? start + 1 : start}-${body.length - 1}/${body.length}`});
    return res.end(payload);
  }
  res.writeHead(200, {'Content-Length':body.length, 'Accept-Ranges':'bytes'}); res.end(body);
}).listen(process.env.PORT || 49121, '127.0.0.1');
