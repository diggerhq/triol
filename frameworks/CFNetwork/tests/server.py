"""Guest-local HTTPS fixture server for N07. Original Tirol test code.

Usage: server.py DIR. DIR holds ca-signed.pem/key (SAN localhost), self.pem/key
(self-signed) and other.pem/key (CA-signed for other.invalid). Serves three
TLS listeners on 127.0.0.1 and writes "trusted untrusted mismatch" ports to
DIR/ports once listening. Binds loopback only; no external network.
"""
import hashlib
import http.server
import os
import ssl
import sys
import threading
import time

HERE = sys.argv[1]
HITS = {}
LOCK = threading.Lock()
FILE = bytes((i * 7 + 3) % 251 for i in range(100000))


def hit(name):
    with LOCK:
        HITS[name] = HITS.get(name, 0) + 1
        return HITS[name]


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'

    def log_message(self, *args):
        pass

    def send(self, status, body=b'', headers=()):
        self.send_response(status)
        for k, v in headers:
            self.send_header(k, v)
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        if self.command != 'HEAD':
            self.wfile.write(body)

    def body(self):
        n = int(self.headers.get('Content-Length') or 0)
        return self.rfile.read(n) if n else b''

    def route(self):
        path = self.path.split('?')[0]
        data = self.body()
        if path == '/start':
            self.send(302, b'moved', [('Location', '/step2'),
                                       ('Set-Cookie', 'a=1; Path=/'),
                                       ('Set-Cookie', 'gone=x; Path=/')])
        elif path == '/step2':
            port = self.server.server_address[1]
            self.send(301, b'', [('Location', f'https://localhost:{port}/final'),
                                 ('Set-Cookie', 'b=2; Path=/; HttpOnly; Secure'),
                                 ('Set-Cookie', 'gone=; Path=/; Max-Age=0'),
                                 ('Set-Cookie', 'scoped=3; Path=/private')])
        elif path == '/final':
            cookie = self.headers.get('Cookie', '')
            self.send(200, f'cookie={cookie}\n'.encode(),
                      [('Content-Type', 'text/plain; charset=utf-8')])
        elif path == '/file':
            self.send(200, FILE, [('Content-Type', 'application/octet-stream')])
        elif path == '/upload':
            digest = hashlib.sha256(data).hexdigest()
            self.send(200, f'{self.command} {len(data)} {digest}\n'.encode(),
                      [('Content-Type', 'text/plain')])
        elif path == '/post-303':
            self.send(303, b'', [('Location', '/method')])
        elif path == '/method':
            self.send(200, f'{self.command} {len(data)}\n'.encode(),
                      [('Content-Type', 'text/plain')])
        elif path == '/cached':
            n = hit('cached')
            self.send(200, f'cached body {n}\n'.encode(),
                      [('Content-Type', 'text/plain'),
                       ('Cache-Control', 'max-age=600')])
        elif path == '/etag':
            if self.headers.get('If-None-Match') == '"v1"':
                hit('etag-304')
                self.send(304, b'', [('ETag', '"v1"'), ('Cache-Control', 'no-cache')])
            else:
                n = hit('etag-200')
                self.send(200, f'etag body {n}\n'.encode(),
                          [('Content-Type', 'text/plain'), ('ETag', '"v1"'),
                           ('Cache-Control', 'no-cache')])
        elif path == '/nostore':
            n = hit('nostore')
            self.send(200, f'nostore {n}\n'.encode(),
                      [('Cache-Control', 'no-store, max-age=600')])
        elif path == '/hits':
            with LOCK:
                text = ' '.join(f'{k}={HITS[k]}' for k in sorted(HITS))
            self.send(200, (text + '\n').encode(), [('Content-Type', 'text/plain')])
        elif path == '/loop':
            self.send(302, b'', [('Location', '/loop')])
        elif path == '/slow':
            self.send_response(200)
            self.send_header('Content-Length', '1000000')
            self.end_headers()
            self.wfile.write(b'x' * 1000)
            self.wfile.flush()
            time.sleep(3)
        else:
            self.send(404, b'missing\n', [('Content-Type', 'text/plain')])

    do_GET = do_POST = do_PUT = do_HEAD = do_DELETE = route


def serve(name):
    srv = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Handler)
    srv.daemon_threads = True
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.load_cert_chain(os.path.join(HERE, name + '.pem'),
                        os.path.join(HERE, name + '.key'))
    ctx.set_alpn_protocols(['http/1.1'])
    srv.socket = ctx.wrap_socket(srv.socket, server_side=True)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv.server_address[1]


ports = [serve(n) for n in ('ca-signed', 'self', 'other')]
with open(os.path.join(HERE, 'ports.tmp'), 'w') as f:
    f.write(' '.join(map(str, ports)) + '\n')
os.rename(os.path.join(HERE, 'ports.tmp'), os.path.join(HERE, 'ports'))
threading.Event().wait()
