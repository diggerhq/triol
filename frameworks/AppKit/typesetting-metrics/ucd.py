# SPDX-License-Identifier: Apache-2.0
"""Stage Unicode 16 test data in scratch for I01, using #347's licence record."""
import hashlib
import io
import json
from pathlib import Path
import sys
import urllib.request
import zipfile

scratch, source = map(Path, sys.argv[1:3])
spec = json.loads((source / 'import/ucd-15.1.0.json').read_text())
spec.update(name='ucd-16.0.0', url='https://www.unicode.org/Public/16.0.0/ucd/UCD.zip',
            revision='sha256:c86dd81f2b14a43b0cc064aa5f89aa7241386801e35c59c7984e579832634eb2',
            subset=['auxiliary/GraphemeBreakTest.txt', 'BidiCharacterTest.txt'],
            note='Test data only. ucd.py stages the verified zip subset for I01.')
data = (Path(sys.argv[3]).read_bytes() if len(sys.argv) > 3
        else urllib.request.urlopen(spec['url'], timeout=90).read())
if 'sha256:' + hashlib.sha256(data).hexdigest() != spec['revision']:
    sys.exit('Wrong UCD.zip digest')
stage = scratch / 'stage'
with zipfile.ZipFile(io.BytesIO(data)) as archive:
    for name in spec['subset']:
        dest = stage / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(archive.read(name))
lic = Path('LICENSES/Unicode-3.0.txt')
text = (source / 'third_party/ucd' / lic).read_bytes()
if hashlib.sha256(text).hexdigest() != spec['license_texts']['Unicode-3.0']['sha256']:
    sys.exit('Wrong Unicode licence digest')
(stage / lic).parent.mkdir()
(stage / lic).write_bytes(text)
(scratch / 'spec.json').write_text(json.dumps(spec))
