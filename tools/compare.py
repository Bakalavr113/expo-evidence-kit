"""Compare Rust to Node, or to a previously built Rust search benchmark."""
import argparse
import json
import math
import platform
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SIZES = [1000, 10000, 100000, 250000]
QUERIES = range(5, 105)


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
        if not math.isfinite(float(ms)) or float(ms) < 0 or not all(-1 <= s <= 1 for s in scores):
            raise ValueError(f'Invalid measurement at {key}')
        results[key] = (float(ms), ids, scores)
    if set(results) != {(n, i) for n in SIZES for i in QUERIES}:
        raise ValueError('Missing or unexpected query')
    return results


def verify(reference, candidate, tolerance):
    for key, (_, ids, scores) in reference.items():
        _, other, values = candidate[key]
        if ids != other or any(not math.isclose(x, y, rel_tol=0, abs_tol=tolerance)
                               for x, y in zip(scores, values)):
            raise ValueError(f'Ranking mismatch at {key}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baseline', type=Path, help='old Rust search executable, runs three pairs')
    args = parser.parse_args()
    current = ('cargo', 'bench', '--locked', '--manifest-path', 'rust/Cargo.toml',
               '--bench', 'search', '--', '--scale')
    info = dict(os=platform.system(), arch=platform.machine(), rust=run('rustc', '-V'),
                dimensions=384, queries_per_size=len(QUERIES))
    if args.baseline:
        commands = {'baseline': (str(args.baseline.resolve()), '--scale'), 'rust': current}
        info.update(baseline=args.baseline.name, pairs=3, absolute_tolerance=0)
    else:
        commands = {'rust': current, 'node': ('node', '--experimental-strip-types', 'tools/search.mts', '--scale')}
        info.update(node=run('node', '-v'), pairs=1, absolute_tolerance=1e-10)
    runs = {label: [] for label in commands}
    for i in range(info['pairs']):
        for label in (reversed(commands) if i % 2 else commands):
            runs[label].append(measure(*commands[label]))
        left, right = runs.values()
        verify(left[-1], right[-1], info['absolute_tolerance'])
    rows = []
    for n in SIZES:
        row = dict(vectors=n)
        for label, samples in runs.items():
            times = sorted(data[n, i][0] for data in samples for i in QUERIES)
            row[label] = dict(p50_ms=times[len(times) // 2 - 1], p95_ms=times[len(times) * 95 // 100 - 1])
        rows.append(row)
    print(json.dumps(dict(**info, matched_queries=len(SIZES) * len(QUERIES) * info['pairs'],
                          results=rows), indent=2))


if __name__ == '__main__':
    main()
