"""Recreate the frozen study. Run from repository root with Python 3.10+ and curl."""
import json,subprocess,concurrent.futures as cf,datetime as dt, pathlib,csv,urllib.parse
out=pathlib.Path('research')
def fetch(url):
 b=subprocess.check_output(['curl','--max-time','60','-fsSL',url])
 return json.loads(b)
names='react-native-rag @react-native-rag/executorch @react-native-rag/op-sqlite llama.rn react-native-executorch onnxruntime-react-native @op-engineering/op-sqlite expo-sqlite'.split()
def measure(name):
 url='https://api.npmjs.org/downloads/range/2026-06-17:2026-12-13/'+name
 r=fetch(url)
 rows=r['downloads']
 assert r['package']==name and len(rows)==180 and all(d['day']==str(dt.date(2026,6,17)+dt.timedelta(i)) for i,d in enumerate(rows))
 totals=[sum(d['downloads'] for d in rows[i:i+30]) for i in range(0,180,30)]
 print(name,totals,flush=True)
 return name,[d['downloads'] for d in rows]
if __name__=='__main__':
 with cf.ThreadPoolExecutor(10) as pool:
  data=dict(pool.map(measure,names))
 with (out/'downloads.csv').open('w') as f:
  w=csv.writer(f,lineterminator='\n');w.writerow(['day',*names])
  for i in range(180): w.writerow([dt.date(2026,6,17)+dt.timedelta(i),*[data[n][i] for n in names]])
