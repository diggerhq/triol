#!/usr/bin/env python3
"""Tirol planning tool. Local, offline, single coordinator. Does not run agents."""
import argparse, json, os, re, sys
from pathlib import Path
from graphlib import TopologicalSorter
from itertools import combinations
from contextlib import contextmanager

ROOT=Path(__file__).resolve().parent
COORD=ROOT/'.coord'
STATE=COORD/'state.json'

def require(test,msg):
    if not test:
        raise ValueError(msg)

def validate(items):
    ids={}
    for j in items:
        for key in ('id','track','title','owns','work','accept'):
            require(isinstance(j.get(key),str) and j[key].strip(), 'Missing '+key)
        i=j['id']
        require(re.fullmatch(r'[A-Z][A-Z0-9-]*',i) and i not in ids,'Bad or duplicate ID '+i)
        require(isinstance(j.get('needs'),list) and all(isinstance(n,str) for n in j['needs']),i+' needs')
        require(len(j['needs'])==len(set(j['needs'])),i+' duplicate prerequisite')
        require(re.fullmatch(r'[a-zA-Z0-9_-]+(?:/[a-zA-Z0-9_-]+)+',j['owns']),i+' bad owner')
        require(j['owns'].split('/')[0] not in {'planning','docs','examples'},i+' reserved')
        ids[i]=j
    for i,j in ids.items():
        require(set(j['needs'])<=ids.keys(),i+' has an unknown dependency')
    list(TopologicalSorter({i:j['needs'] for i,j in ids.items()}).static_order())
    for x,y in combinations(ids.values(),2):
        a=x['owns']+'/'; b=y['owns']+'/'
        if a.startswith(b) or b.startswith(a):
            # A follow-up may own an accepted ticket's path only if it needs that ticket (docs/decisions.md).
            require(x['id'] in y['needs'] or y['id'] in x['needs'],x['id']+' ownership overlaps '+y['id'])
    return ids

@contextmanager
def lock():
    COORD.mkdir(exist_ok=True)
    f=COORD/'coordinator.lock'
    try:
        fd=os.open(f,os.O_CREAT|os.O_EXCL|os.O_WRONLY,0o600)
    except FileExistsError:
        raise ValueError('Another coordinator holds the lock. Check for an interrupted call.')
    try:
        os.close(fd)
        yield
    finally:
        f.unlink()

def prompt(job,jobs):
    i=job['id']
    req='\n'.join('- '+d+'  '+jobs[d]['owns']+'/' for d in job['needs']) or 'No predecessors.'
    return f"""# {i}  {job['title']}

Act as the owner of this single ticket in your assigned isolated Git worktree.
Your exclusive writable subtree is `{job['owns']}/`. Keep temporary build products out of Git.
Read README.md, AGENTS.md, docs/linux.md and docs/contracts.md. Consult docs/kernel.md
and docs/abi.md for the relevant technical details. For G tickets act as an independent evaluator.
Do not assume any proposed feature is already implemented. Check the merged base first.

## Inputs

{req}

## Assignment

{job['work']}

## Evidence required

{job['accept']}

## Return

Work within one focused PR. Run the smallest real tests you can, add negative coverage,
then report your branch, commit, changed paths, exact commands, logs or artifact IDs, observed
outcomes, remaining unknowns, and any proposed child tickets. Use the report template in
examples/return.md. If a required interface is missing, submit a minimal failing example to
the coordinator. Never silently replace a reference result or edit a shared contract.

"""+(ROOT/'AGENTS.md').read_text()+'\n'+(ROOT/'docs/contracts.md').read_text()

def main():
    p=argparse.ArgumentParser(description=__doc__)
    sub=p.add_subparsers(dest='cmd',required=True)
    for n in ['check','ready','status']: sub.add_parser(n)
    for n in ['prompt','release','accept','reopen','enable']:
        sp=sub.add_parser(n)
        sp.add_argument('id')
        if n=='accept':
            sp.add_argument('--commit',required=True)
            sp.add_argument('--evidence',required=True)
    batch=sub.add_parser('batch')
    batch.add_argument('--slots',type=int,default=12,help='maximum total open reservations')
    batch.add_argument('--out',type=Path,required=True,help='new output directory')
    batch.add_argument('--only',nargs='+',help='choose specific ready IDs')
    a=p.parse_args()
    jobs=validate(json.loads((ROOT/'planning/tasks.json').read_text()))
    if a.cmd=='check':
        print(f'{len(jobs)} tasks, unique paths, valid DAG, {sum(not j["needs"] for j in jobs.values())} roots')
        return
    if hasattr(a,'id'): require(a.id in jobs,'Unknown task')
    if a.cmd=='prompt':
        print(prompt(jobs[a.id],jobs))
        return
    with lock():
        st=json.loads(STATE.read_text()) if STATE.exists() else dict(done={},active=[],enabled=[])
        done=st['done']; active=st['active']; enabled=st['enabled']
        require(set(done)|set(active)|set(enabled)<=jobs.keys(),'Unknown task in state')
        require(not set(done).intersection(active),'State overlaps')
        require(all(set(jobs[i]['needs'])<=done.keys() for i in [*done,*active]),'Changed prerequisites for accepted or active task. Revert change and reopen first.')
        def why(i):
            j=jobs[i]
            if i in done:return 'accepted'
            if i in active:return 'reserved'
            if j['track'] not in ('core','v2-core','v2-gate') and i not in enabled:return 'opt-in'
            missing=[d for d in j['needs'] if d not in done]
            return 'waiting '+','.join(missing) if missing else 'ready'
        free=[i for i in jobs if why(i)=='ready']
        if a.cmd in ['status','ready']:
            for i in (jobs if a.cmd=='status' else free):
                print(i,why(i),jobs[i]['title'],sep=' | ')
            if a.cmd=='ready' and not free: print('No unreserved ready work. Inspect status.')
            return
        if a.cmd=='batch':
            require(a.slots>0,'Need positive slots')
            chosen=a.only if a.only else free
            require(set(chosen)<=set(free) and len(chosen)==len(set(chosen)),'Requested task is not ready or duplicated')
            room=max(0,a.slots-len(active))
            require(not a.only or len(chosen)<=room,'Not enough free slots for requested tasks')
            chosen=chosen[:room]
            require(chosen,'No free slots or ready tasks')
            a.out.mkdir(parents=True,exist_ok=False)
            for i in chosen:
                (a.out/(i+'.md')).write_text(prompt(jobs[i],jobs))
            active.extend(chosen)
            result='Reserved '+' '.join(chosen)+'. Send each prompt to a separate agent.'
        elif a.cmd=='enable':
            def enable(i):
                if i in enabled:return
                enabled.append(i)
                for dep in jobs[i]['needs']: enable(dep)
            enable(a.id)
            result='Enabled '+a.id+' and prerequisites.'
        elif a.cmd in ['accept','release']:
            require(a.id in active,'Task has no reservation')
            active.remove(a.id)
            if a.cmd=='accept':
                require(re.fullmatch('[0-9a-f]{7,64}',a.commit),'Expect lowercase merge commit hash')
                require(a.evidence.strip(),'Supply evidence URI or path')
                done[a.id]=dict(commit=a.commit,evidence=a.evidence)
            result=a.cmd+' '+a.id
        elif a.cmd=='reopen':
            affected={a.id}
            while True:
                old=len(affected)
                affected.update(i for i,j in jobs.items() if affected.intersection(j['needs']))
                if len(affected)==old:break
            require(not affected.intersection(active),'Stop and release affected reservations first')
            for i in affected: done.pop(i,None)
            result='Reopened subtree '+' '.join(sorted(affected))
        temp=STATE.with_suffix('.tmp')
        temp.write_text(json.dumps(st,indent=2)+'\n')
        temp.replace(STATE)
        print(result)

if __name__=='__main__':
    try:main()
    except (ValueError,KeyError,OSError) as exc:
        sys.exit(str(exc))
