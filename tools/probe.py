"""Local SQLite FTS5 reference only. No production data or network."""
from pathlib import Path
import sqlite3, statistics, time, tempfile, sys, json, platform
def connect(path):
    db=sqlite3.connect(path)
    db.execute("CREATE VIRTUAL TABLE IF NOT EXISTS docs USING fts5(workspace UNINDEXED, id UNINDEXED, body)")
    return db

def search(db, workspace, query):
    literal='"'+query.replace('"','""')+'"'
    return db.execute("SELECT id,body FROM docs WHERE docs MATCH ? AND workspace=? ORDER BY rank, id LIMIT 5",(literal,workspace)).fetchall()

def check(path):
    db=connect(path)
    with db:
        db.executemany("INSERT INTO docs VALUES(?,?,?)",[
          ('hotel','A','INV-418 is payable within 30 days.'),
          ('restaurant','B','INV-418 is payable within 90 days.'),
          ('hotel','C','INV-4180 is payable within 45 days.')])
    assert search(db,'hotel','INV-418')==[('A','INV-418 is payable within 30 days.')]
    assert not search(db,'hotel','INV-999')
    with db:
        db.execute("DELETE FROM docs WHERE id='A'")
        db.execute("INSERT INTO docs VALUES('hotel','A','INV-418 due in 14 days.')")
    db.close()
    db=connect(path)
    assert search(db,'hotel','INV-418')==[('A','INV-418 due in 14 days.')]
    with db: db.execute("DELETE FROM docs WHERE id='A'")
    assert not search(db,'hotel','INV-418')
    assert search(db,'restaurant','INV-418')[0][0]=='B'
    db.close()

def benchmark(path):
    db=connect(path)
    results=[]
    prev=0
    for size in [1000,10000,100000]:
        with db:
            db.executemany("INSERT INTO docs VALUES(?,?,?)",
             [('hotel',str(i),f"Invoice INV-{i} from supplier {i%97} due in {i%31+1} days.") for i in range(prev,size)])
        prev=size
        for mode in ['identifier','common']:
            times=[]
            for j in range(105):
                i=j*7919%size
                q=f'INV-{i}' if mode=='identifier' else 'supplier'
                start=time.perf_counter_ns()
                rows=search(db,'hotel',q)
                times.append((time.perf_counter_ns()-start)/1e6)
                assert (len(rows)==1 and rows[0][0]==str(i)) if mode=='identifier' else len(rows)==5
            t=sorted(times[5:])
            results.append(dict(rows=size,query=mode,p50_ms=round(statistics.median(t),4),p95_ms=round(t[94],4),bytes=path.stat().st_size))
    db.close()
    print(json.dumps(dict(machine=platform.machine(),os=platform.system(),sqlite=sqlite3.sqlite_version,results=results),indent=2))

with tempfile.TemporaryDirectory() as folder:
    check(Path(folder)/'test.db')
    if '--scale' in sys.argv: benchmark(Path(folder)/'bench.db')
    else: print("PASS: workspace, near ID, no match, replacement, reopen and delete")
