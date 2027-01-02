"""Write source mutants of src/ for check.sh. Each must fail the transcript.
usage: mutants.py REPO_DIR OUT_DIR; prints "name dir" per mutant."""
from pathlib import Path
import shutil
import sys

here, out = Path(sys.argv[1]), Path(sys.argv[2])
MUTANTS = {
    # trust: accept every chain (ignore S02 and the delegate)
    'trust-accept-all': ('session.c', 'if (!ok)\n        X509_STORE_CTX_set_error', 'ok = 1;\n    if (!ok)\n        X509_STORE_CTX_set_error'),
    # trust: let libcurl's default verification decide instead of S02
    'trust-no-callback': ('session.c', 'curl_easy_setopt(e, CURLOPT_SSL_CTX_FUNCTION, sslctx_cb);', '(void)sslctx_cb;'),
    # cookies: path attribute ignored on match
    'cookie-any-path': ('cookies.c', 'if (!path_match(u->path, c->path))', 'if (0 && !path_match(u->path, c->path))'),
    # cookies: Max-Age=0 does not delete
    'cookie-no-delete': ('cookies.c', 'if (max_age <= 0)\n            expired = 1;', 'if (max_age <= 0)\n            c.expires = 0;'),
    # redirects: 303 keeps POST
    'redirect-keep-post': ('session.c', '(status == 303 && strcmp(m, "HEAD"))', '(0 && status == 303 && strcmp(m, "HEAD"))'),
    # redirects: no limit
    'redirect-unlimited': ('session.c', '++t->redirects > TN_MAX_REDIRECTS', '++t->redirects > 100000'),
    # cache: never fresh
    'cache-never-fresh': ('cache.c', 'now - e->stored < e->lifetime', '0'),
    # cache: ignore no-store
    'cache-ignore-no-store': ('cache.c', 'if (a.no_store || b.no_store)', 'if (0 && (a.no_store || b.no_store))'),
    # downloads: file kept after the delegate returns
    'download-keep-file': ('session.c', 'unlink(t->dl_path);\n    free(t->dl_path);\n    t->dl_path = NULL;\n    return TN_URL_OK;', 't->dl_path = NULL;\n    return TN_URL_OK;'),
}
for name, (file, old, new) in MUTANTS.items():
    d = out / name
    shutil.copytree(here / 'src', d / 'src')
    p = d / 'src' / file
    text = p.read_text()
    assert text.count(old) == 1, f'{name}: pattern not unique in {file}'
    p.write_text(text.replace(old, new))
    print(name, d)
