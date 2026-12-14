"""Run sequentially on an idle host. Print JSON only after all top-five checks pass."""
import json
import math
import platform
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def run(*cmd):
    return subprocess.check_output(cmd, cwd=ROOT, text=True).strip()


def measure(*cmd):
    results = {}
    for line in run(*cmd).splitlines():
        count, query, ms, payload = line.split(' ', 3)
        ids, end = json.JSONDecoder().raw_decode(payload)
        scores = json.loads(payload[end:])
        key = int(count), int(query)
        if key in results or len(set(ids)) != 5 or len(ids) != 5 or len(scores) != 5:
            raise ValueError(f'Invalid result at {key}')
        results[key] = (float(ms), ids, scores)
    return results


def main():
    rust = measure('cargo', 'bench', '--locked', '--manifest-path', 'rust/Cargo.toml',
                   '--bench', 'search', '--', '--scale')
    node = measure('node', '--experimental-strip-types', 'tools/search.mts', '--scale')
    sizes = [1000, 10000, 100000, 250000]
    if rust.keys() != node.keys() or set(rust) != {(n, i) for n in sizes for i in range(5, 105)}:
        raise ValueError('Missing or unexpected query')
    for key, (_, ids, scores) in rust.items():
        _, other, values = node[key]
        if ids != other or any(not math.isclose(x, y, rel_tol=0, abs_tol=1e-10)
                               for x, y in zip(scores, values)):
            raise ValueError(f'Ranking mismatch at {key}')
    rows = []
    for n in sizes:
        row = dict(vectors=n)
        for label, data in [('rust', rust), ('node', node)]:
            times = sorted(data[n, i][0] for i in range(5, 105))
            row[label] = dict(p50_ms=times[49], p95_ms=times[94])
        rows.append(row)
    print(json.dumps(dict(os=platform.system(), arch=platform.machine(),
                          rust=run('rustc', '-V'), node=run('node', '-v'),
                          dimensions=384, queries_per_size=100, matched_queries=len(rust),
                          results=rows), indent=2))


if __name__ == '__main__':
    main()
