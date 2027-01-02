"""Extract unrestricted TLS anchors from the pinned NSS snapshot only."""
import hashlib
import json
from pathlib import Path
import re
import ssl
import sys

data = Path(sys.argv[1]).read_bytes()
spec = json.loads(Path(__file__).with_name('nss.json').read_text())
if hashlib.sha256(data).hexdigest() != spec['files']['certdata.txt'][1]:
    sys.exit('unexpected NSS snapshot')


def octets(block, name):
    value = block.split(name + ' MULTILINE_OCTAL\n', 1)[1].split('\nEND', 1)[0]
    return bytes(int(n, 8) for n in re.findall(r'\\([0-7]{3})', value))


certs = {}
roots = []
for block in data.decode().split('\nCKA_CLASS CK_OBJECT_CLASS ')[1:]:
    kind = block.splitlines()[0]
    if kind == 'CKO_CERTIFICATE':
        key = (octets(block, 'CKA_ISSUER'), octets(block, 'CKA_SERIAL_NUMBER'))
        certs[key] = block
    elif kind == 'CKO_NSS_TRUST' and 'CKA_TRUST_SERVER_AUTH CK_TRUST CKT_NSS_TRUSTED_DELEGATOR' in block:
        key = (octets(block, 'CKA_ISSUER'), octets(block, 'CKA_SERIAL_NUMBER'))
        cert = certs[key]
        if 'CKA_NSS_SERVER_DISTRUST_AFTER CK_BBOOL CK_FALSE' in cert:
            roots.append(ssl.DER_cert_to_PEM_cert(octets(cert, 'CKA_VALUE')))
bundle = ''.join(roots)
store = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
store.load_verify_locations(cadata=bundle)
if store.cert_store_stats()['x509_ca'] != len(roots):
    sys.exit('duplicate or invalid CA')
print(bundle, end='')
