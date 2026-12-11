#!/usr/bin/env python3
"""#1143: scripts/ci/preflight.sh の下請け。push 前に、CI でだけ落ちていた所を手元で確かめる。

  evidence      maven.yml の「Require ...」の step を、手元にある証跡だけで流す
  surefire      指定したテストの surefire の報告に、失敗・skip・ゼロ件がないことを確かめる
  chrome-flags  Chrome 系の起動（playwright・VS Code）が --password-store=basic を付けていることを確かめる

標準ライブラリと、CI の検査（scripts/tests/test_ci_workflows.py）がすでに使う PyYAML だけを使う。
"""
import argparse
import glob
import os
from pathlib import Path
import re
import subprocess
import sys
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[2]
WORKFLOW = ROOT / '.github/workflows/maven.yml'
# 証跡の場所: <module>/target/... と、根の target/...（verify-optin-tests の証跡）。
EVIDENCE = re.compile(r'(?<![\w$/.-])((?:[\w.-]+/)*target/[\w./*{}-]+)')
EXPRESSION = re.compile(r'\$\{\{\s*([^}]*?)\s*\}\}')
# 証跡を作る側の行（ビルド・テストの実行）は手元では流さない。検査の行だけを流す。
PRODUCER = re.compile(r'(?<![\w-])(?:mvn|cargo|npm|npx|node|xvfb-run|rustup)(?![\w-])')
PASSWORD_STORE = '--password-store=basic'
# Chrome / Chromium / Electron（VS Code）を起動する呼び出し。
BROWSER_LAUNCH = re.compile(r'\b(?:chromium\.launch(?:PersistentContext)?|puppeteer\.launch|runTests)\s*\(')
SCRIPT_SUFFIXES = ('.mjs', '.cjs', '.js', '.ts')


# ---- evidence -------------------------------------------------------------------------------

def logical_lines(script):
    """行末の `\\` で続く行を 1 つにまとめる（GitHub の run は bash -e で 1 行ずつ止まる）。"""
    lines, pending = [], ''
    for line in script.splitlines():
        if line.rstrip().endswith('\\'):
            pending += line.rstrip()[:-1] + ' '
            continue
        lines.append(pending + line)
        pending = ''
    if pending:
        lines.append(pending)
    return [line for line in lines if line.strip() and not line.strip().startswith('#')]


def substitute(script):
    """github.workspace だけを置き換える。ほかの式を含む step は手元で再現できない。"""
    unknown = []

    def replace(match):
        if match.group(1) == 'github.workspace':
            return str(ROOT)
        unknown.append(match.group(1))
        return match.group(0)

    return EXPRESSION.sub(replace, script), unknown


def present(path):
    if any(ch in path for ch in '*?{'):
        return bool(glob.glob(str(ROOT / path)))
    return (ROOT / path).exists()


def require_steps(workflow):
    import yaml
    document = yaml.safe_load(workflow.read_text(encoding='utf-8'))
    for job_name, job in document['jobs'].items():
        for step in job.get('steps', []):
            if step.get('name', '').startswith('Require') and 'run' in step:
                yield job_name, step


def run_bash(lines, trace=False):
    command = ['bash', '-e', '-o', 'pipefail'] + (['-x'] if trace else []) + ['-c', '\n'.join(lines)]
    return subprocess.run(command, cwd=ROOT, text=True, capture_output=True, env=dict(os.environ))


def evidence(args):
    ran = failed = skipped = missing_total = 0
    for job_name, step in require_steps(args.workflow):
        label = f"{job_name}: {step['name']}"
        script, unknown = substitute(step['run'])
        if step.get('working-directory') or unknown:
            reason = '作業場所の指定' if step.get('working-directory') else '式 ' + ', '.join(unknown)
            if args.verbose:
                print(f'[skip] {label}（手元で決まらない: {reason}）')
            skipped += 1
            continue
        kept, missing, found = [], [], 0
        for line in logical_lines(script):
            if PRODUCER.search(line):
                continue
            paths = EVIDENCE.findall(line)
            absent = [path for path in paths if not present(path)]
            if absent:
                missing.extend(absent)
                continue
            found += bool(paths)
            kept.append(line)
        missing_total += len(missing)
        if not found:
            if args.verbose:
                print(f'[skip] {label}（証跡が未生成: {", ".join(sorted(set(missing))) or "なし"}）')
            skipped += 1
            continue
        ran += 1
        note = f'（未生成の証跡を読む行 {len(missing)} を外した）' if missing else ''
        if run_bash(kept).returncode == 0:
            print(f'[ok]   {label}{note}')
            continue
        failed += 1
        print(f'[FAIL] {label}{note}')
        traced = run_bash(kept, trace=True)
        for line in (traced.stdout + traced.stderr).splitlines()[-6:]:
            print(f'         {line}')
    print(f'maven.yml の証跡: 流した step {ran}・失敗 {failed}・流さなかった step {skipped}'
          f'（未生成の証跡を読む行 {missing_total}）')
    if args.require_some and ran == 0:
        print('流せた step がない: 先に関係するテストを流して証跡を作る', file=sys.stderr)
        return 1
    return 1 if failed else 0


# ---- surefire -------------------------------------------------------------------------------

def surefire(args):
    """mvn の終了コードは assumption の skip を成功とみなすので、報告そのものを読む。"""
    status = 0
    for name in [name for name in args.classes.split(',') if name]:
        reports = sorted(report for directory in args.reports
                         for report in glob.glob(str(directory / f'TEST-*.{name}.xml')))
        if len(reports) != 1:
            print(f'[FAIL] {name}: 報告が {len(reports)} 件（{", ".join(map(str, args.reports))}）')
            status = 1
            continue
        root = ET.parse(reports[0]).getroot()
        counts = {key: int(root.get(key, '0')) for key in ('tests', 'failures', 'errors', 'skipped')}
        bad = counts['tests'] == 0 or counts['failures'] or counts['errors'] or counts['skipped']
        print(f"[{'FAIL' if bad else 'ok'}] {name}: " + ' '.join(f'{k}={v}' for k, v in counts.items()))
        if bad:
            status = 1
            for case in root.iter('testcase'):
                for child in case:
                    if child.tag in ('failure', 'error', 'skipped'):
                        message = (child.get('message') or '').splitlines()[:1]
                        print(f"         {child.tag}: {case.get('name')} {''.join(message)[:200]}")
    return status


# ---- chrome-flags ---------------------------------------------------------------------------

def tracked_scripts():
    listed = subprocess.run(['git', 'ls-files', '-z', '--', *[f'*{s}' for s in SCRIPT_SUFFIXES]],
                            cwd=ROOT, capture_output=True, check=True).stdout.decode().split('\0')
    return [path for path in listed if path and 'node_modules/' not in path]


def launch_call(text, start):
    """起動の呼び出しの括弧の中身（対応する ')' まで）。"""
    depth, index = 0, text.index('(', start)
    for position in range(index, len(text)):
        if text[position] == '(':
            depth += 1
        elif text[position] == ')':
            depth -= 1
            if depth == 0:
                return text[index:position + 1]
    return text[index:]


def chrome_flags(args):
    bad = []
    launches = 0
    for path in tracked_scripts():
        text = (ROOT / path).read_text(encoding='utf-8', errors='replace')
        for match in BROWSER_LAUNCH.finditer(text):
            # runTests は @vscode/test-electron（VS Code）だけを対象にする。
            if match.group(0).startswith('runTests') and '@vscode/test-electron' not in text:
                continue
            launches += 1
            call = launch_call(text, match.start())
            if PASSWORD_STORE not in call:
                line = text.count('\n', 0, match.start()) + 1
                bad.append(f'{path}:{line}: {match.group(0)}…) に {PASSWORD_STORE} がない')
    for message in bad:
        print(f'[FAIL] {message}')
    print(f'Chrome 系の起動 {launches} 件のうち {PASSWORD_STORE} がないもの {len(bad)} 件')
    return 1 if bad or launches == 0 else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest='command', required=True)
    p = commands.add_parser('evidence', help='maven.yml の Require の step を手元の証跡で流す')
    p.add_argument('--workflow', type=Path, default=WORKFLOW)
    p.add_argument('--require-some', action='store_true', help='1 つも step を流せなかったら失敗にする')
    p.add_argument('-v', '--verbose', action='store_true', help='流さなかった step と理由も出す')
    p.set_defaults(run=evidence)
    p = commands.add_parser('surefire', help='surefire の報告に失敗・skip・ゼロ件がないことを確かめる')
    p.add_argument('--reports', type=Path, action='append', required=True, help='surefire-reports（複数可）')
    p.add_argument('--classes', required=True, help='単純クラス名をカンマで区切る')
    p.set_defaults(run=surefire)
    p = commands.add_parser('chrome-flags', help=f'Chrome 系の起動が {PASSWORD_STORE} を付けているか')
    p.set_defaults(run=chrome_flags)
    args = parser.parse_args()
    sys.exit(args.run(args))


if __name__ == '__main__':
    main()
