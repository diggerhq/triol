import json
from pathlib import Path
root=Path(__file__).resolve().parent
jobs=json.loads((root/'tasks.json').read_text())
out=['flowchart TD']
for j in jobs:
    out.append('  '+j['id']+'["'+j['id']+' '+j['title'].replace('"',"'")+'"]')
for j in jobs:
    out.extend('  '+d+' --> '+j['id'] for d in j['needs'])
(root/'graph.mmd').write_text('\n'.join(out)+'\n')
