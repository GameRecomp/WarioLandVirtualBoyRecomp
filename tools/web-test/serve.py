# SPDX-License-Identifier: MIT
# Test server for the browser player in a headless browser (tools/web-test/run):
#   python3 serve.py SITE_DIR OUT_DIR PORT
# serves the site, /t/ (this directory), /orig/ (the player's dump, local only) and /traces/ (the
# recorded sessions and their frame hashes); POST /<name> lands in OUT_DIR. Taken over from
# TechnoMageRecomp.
import http.server, os, sys, urllib.parse
SITE, OUT = sys.argv[1], sys.argv[2]
ROOT = os.getcwd()
class H(http.server.SimpleHTTPRequestHandler):
    extensions_map = {**http.server.SimpleHTTPRequestHandler.extensions_map, '.wasm': 'application/wasm', '.js': 'text/javascript'}
    def translate_path(self, path):
        p = urllib.parse.unquote(urllib.parse.urlparse(path).path)
        for prefix in ('/orig/', '/traces/'):
            if p.startswith(prefix):
                return os.path.join(ROOT, prefix.strip('/'), p[len(prefix):])
        if p.startswith('/t/'):
            return os.path.join(os.path.dirname(os.path.abspath(__file__)), p[3:])
        return os.path.join(SITE, p.lstrip('/'))
    def log_message(self, *a): pass
    def end_headers(self):
        self.send_header('Cache-Control', 'no-store')
        super().end_headers()
    def do_POST(self):
        n = int(self.headers.get('Content-Length', 0)); data = self.rfile.read(n)
        name = self.path.strip('/').replace('/', '_')
        with open(os.path.join(OUT, name), 'ab' if name == 'log' else 'wb') as f:
            f.write(data + (b'\n' if name == 'log' else b''))
        self.send_response(204); self.end_headers()
http.server.ThreadingHTTPServer(('127.0.0.1', int(sys.argv[3])), H).serve_forever()
