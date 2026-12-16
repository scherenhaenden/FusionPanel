#!/usr/bin/env python3
"""Record bounded qualification results for a clean, exact commit."""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
GATES = {
    'workspace': (['cargo', 'test', '--locked', '--workspace'], 1800),
    'frontend': (['npm', 'run', 'build'], 600),
    'rust_advisories': (['cargo', 'audit', '--deny', 'warnings'], 600),
    'npm_advisories': (['npm', 'audit', '--audit-level=moderate'], 600),
    **{name: (None, 0) for name in ('chaos_partition', 'chaos_node_kill',
       'chaos_disk_full', 'database_failover', 'disaster_recovery',
       'scale_benchmark', 'dependabot', 'signed_artifacts')},
}


def git(*args):
    return subprocess.check_output(['git', *args], cwd=ROOT, text=True).strip()


def run_gate(name, out, env):
    command, timeout = GATES[name]
    result = {'status': 'blocked', 'command': command}
    if command is None:
        result['reason'] = 'dedicated live qualification fixture is not configured'
        return result
    cwd = ROOT / 'frontend' if name in ('frontend', 'npm_advisories') else ROOT
    if not shutil.which(command[0]):
        result['reason'] = 'executable unavailable'
        return result
    log = out / (name + '.log')
    start = time.monotonic()
    try:
        with log.open('wb') as stream:
            proc = subprocess.run(command, cwd=cwd, env=env, stdout=stream,
                                  stderr=subprocess.STDOUT, timeout=timeout, check=False)
        result.update(status='pass' if proc.returncode == 0 else 'fail', exit_code=proc.returncode)
    except subprocess.TimeoutExpired:
        result.update(status='fail', reason='timeout')
    except OSError as exc:
        result.update(reason=str(exc))
    result['seconds'] = round(time.monotonic() - start, 2)
    if log.exists():
        result['log_sha256'] = hashlib.sha256(log.read_bytes()).hexdigest()
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--gate', action='append', choices=GATES)
    args = parser.parse_args()
    out = args.output.resolve()
    if out == ROOT or ROOT in out.parents:
        parser.error('write evidence outside the checkout')
    if git('status', '--porcelain', '--untracked-files=normal'):
        parser.error('qualification requires a clean checkout')
    head = git('rev-parse', 'HEAD')
    if not out.parent.is_dir() or shutil.disk_usage(out.parent).free < 10 * 1024**3:
        parser.error('existing output parent with at least 10 GiB free required')
    out.mkdir(exist_ok=False)
    env = dict(os.environ, CARGO_BUILD_JOBS='2', CARGO_INCREMENTAL='0', RUST_TEST_THREADS='2')
    results = {name: run_gate(name, out, env) for name in dict.fromkeys(args.gate or GATES)}
    if git('rev-parse', 'HEAD') != head or git('status', '--porcelain', '--untracked-files=normal'):
        parser.error('checkout changed during qualification')
    qualified = set(results) == set(GATES) and all(r['status'] == 'pass' for r in results.values())
    report = {'commit': head, 'utc': datetime.datetime.now(datetime.timezone.utc).isoformat(),
              'qualified': qualified, 'gates': results, 'missing': sorted(set(GATES) - set(results))}
    (out / 'qualification.json').write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps({k: report[k] for k in ('commit', 'qualified', 'missing')}))
    return 0 if all(r['status'] == 'pass' for r in results.values()) and (qualified or args.gate) else 1


if __name__ == '__main__':
    sys.exit(main())
