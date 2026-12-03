#!/usr/bin/env python3
"""Regenerate/check upstream C fixtures; no Rust executable is used."""
import argparse
import csv
import hashlib
import io
import json
import math
import os
import pathlib
import re
import subprocess
import tempfile
from build import ROOT, UPSTREAM, build

FIXTURES = ROOT / 'tests/reference'
NAMES = ('wire', 'inverter', 'majority', 'demux')

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def labelled_copy(source, destination):
    """Only labels change; cell order/geometry/buses remain serialized verbatim."""
    mapping = []
    def label(match):
        block = match[0]
        ident = f'c{len(mapping)+1:04}'
        role = re.search(r'^cell_function=(.*)$', block, re.M)[1]
        geo = re.search(r'\[TYPE:QCADDesignObject\](.*?)\[#TYPE:QCADDesignObject\]', block, re.S)[1]
        old = re.search(r'^psz=(.*)$', block, re.M)
        mapping.append(dict(id=ident, role=role, label=old[1] if old else '',
                            x=float(re.search(r'^x=(.*)$', geo, re.M)[1]),
                            y=float(re.search(r'^y=(.*)$', geo, re.M)[1])))
        if old:
            block = block[:old.start()] + 'psz=' + ident + block[old.end():]
        elif role in ('QCAD_CELL_INPUT', 'QCAD_CELL_OUTPUT'):
            # Minimal attached label, parsed by the actual QCADLabel object.
            attached = ('[TYPE:QCADLabel]\n[TYPE:QCADDesignObject]\n' + geo.strip() +
                        '\n[#TYPE:QCADDesignObject]\npsz=' + ident + '\n[#TYPE:QCADLabel]\n')
            block = block.replace('[#TYPE:QCADCell]', attached + '[#TYPE:QCADCell]')
        return block
    text = re.sub(r'\[TYPE:QCADCell\].*?\[#TYPE:QCADCell\]', label, source.read_text(), flags=re.S)
    if not mapping:
        raise RuntimeError(f'no serialized cells in {source}')
    destination.write_text(text)
    return mapping

def canonical_csv(path, mapping, samples):
    rows = list(csv.reader(io.StringIO(path.read_text())))
    ids = [c['id'] for c in mapping if c['role'] in ('QCAD_CELL_INPUT', 'QCAD_CELL_OUTPUT')]
    expected = ['sample', *ids, *(f'clock{k}' for k in range(4))]
    header = rows[0]
    if len(set(header)) != len(header) or set(header) != set(expected) or len(rows) != samples + 1:
        raise RuntimeError(f'invalid trace dimensions/labels: {header}')
    order = [header.index(v) for v in expected]
    out = io.StringIO(newline='')
    writer = csv.writer(out, lineterminator='\n')
    writer.writerow(expected)
    for i, row in enumerate(rows[1:]):
        if len(row) != len(header) or row[0] != str(i):
            raise RuntimeError('invalid samples')
        if any(not math.isfinite(float(v)) for v in row):
            raise RuntimeError('non-finite waveform')
        writer.writerow([row[k] for k in order])
    return out.getvalue().encode()

def portable_compare(saved, generated, mapping, samples, context='waveform'):
    """Compare exact canonical schema/indices/inputs and finite numeric traces."""
    expected = ['sample', *(c['id'] for c in mapping
                if c['role'] in ('QCAD_CELL_INPUT', 'QCAD_CELL_OUTPUT')),
                *(f'clock{k}' for k in range(4))]
    inputs = {c['id'] for c in mapping if c['role'] == 'QCAD_CELL_INPUT'}
    traces = []
    for label, data in (('saved', saved), ('generated', generated)):
        rows = list(csv.reader(io.StringIO(data.decode())))
        if not rows or rows[0] != expected or len(rows) != samples + 1:
            raise RuntimeError(f'{context}: {label} schema/sample count mismatch')
        for i, row in enumerate(rows[1:]):
            if len(row) != len(expected) or row[0] != str(i):
                raise RuntimeError(f'{context}: {label} sample {i}: invalid index/row width')
            try:
                finite = all(math.isfinite(float(v)) for v in row[1:])
            except ValueError as exc:
                raise RuntimeError(f'{context}: {label} sample {i}: invalid number') from exc
            if not finite:
                raise RuntimeError(f'{context}: {label} sample {i}: non-finite waveform')
        traces.append(rows)
    for i, (left, right) in enumerate(zip(traces[0][1:], traces[1][1:])):
        for column, a, b in zip(expected[1:], left[1:], right[1:]):
            a, b = float(a), float(b)
            absolute, relative = ((0., 0.) if column in inputs else
                                  (1e-32, 1e-12) if column.startswith('clock') else
                                  (1e-10, 1e-10))
            error = abs(a - b)
            limit = absolute + relative * max(abs(a), abs(b))
            if error > limit:
                raise RuntimeError(f'{context}: sample {i}, column {column}: saved={a:.17g}, '
                                   f'generated={b:.17g}, abs_error={error:.17g}, '
                                   f'limit={limit:.17g} (abs={absolute:g}, rel={relative:g})')


def portable_provenance(saved, generated):
    """Ignore only host environment and result hashes, not scientific provenance."""
    def contract(manifest):
        result = json.loads(json.dumps(manifest))
        result.pop('environment', None)
        for fixture in result['fixtures'].values():
            fixture.pop('results', None)
        return result
    if contract(saved) != contract(generated):
        raise RuntimeError('portable provenance mismatch: sources/circuits/options/mapping/build contract changed')


def verify_saved_hashes(manifest):
    for name in NAMES:
        for mode in ('legacy', 'corrected'):
            target = FIXTURES/f'{name}-c-{mode}.csv'
            if digest(target) != manifest['fixtures'][name]['results'][mode]:
                raise RuntimeError(f'saved result hash mismatch: {target}')


def run(check, work, portable_check=False):
    if portable_check:
        saved_manifest = json.loads((FIXTURES/'provenance.json').read_text())
        verify_saved_hashes(saved_manifest)
    options = FIXTURES / 'bistable.options'
    samples = int(re.search(r'^number_of_samples=(\d+)$', options.read_text(), re.M)[1])
    manifest = dict(schema=1, upstream_commit=subprocess.check_output(
        ['git', '-C', str(UPSTREAM.parents[1]), 'rev-parse', 'HEAD'], text=True).strip(),
        mode='exhaustive', seeds=[1, 1, 987654321], samples=samples,
        options_sha256=digest(options), sources={}, fixtures={},
        build=dict(compiler='cc', standard='gnu99', optimization='-O2',
                   defines=['STDIO_FILEIO'], linker='--gc-sections',
                   dependencies=['glib-2.0', 'gobject-2.0', 'libm']),
        environment=dict(compiler=subprocess.check_output(['cc', '--version'], text=True).splitlines()[0],
                         glib=subprocess.check_output(['pkg-config', '--modversion', 'glib-2.0'], text=True).strip(),
                         gobject=subprocess.check_output(['pkg-config', '--modversion', 'gobject-2.0'], text=True).strip()))
    # Include headers as well as translation units: changes invalidate provenance.
    for p in sorted(UPSTREAM.rglob('*')):
        if p.is_file() and p.suffix in ('.c', '.h'):
            manifest['sources'][str(p.relative_to(UPSTREAM))] = digest(p)
    for p in (ROOT/'tools/reference').glob('*'):
        if p.suffix in ('.py', '.c'):
            manifest['sources']['adapter/'+p.name] = digest(p)
    maps = {}
    for name in NAMES:
        maps[name] = labelled_copy(FIXTURES / (name+'.qca'), work / (name+'.qca'))
        manifest['fixtures'][name] = dict(circuit_sha256=digest(FIXTURES/(name+'.qca')), cells=maps[name], results={})
    for mode in ('legacy', 'corrected'):
        with (work/(mode+'-build.log')).open('w') as log:
            # Capture compiler diagnostics without hiding failures.
            binary = build(work, mode, log=log)
        for name in NAMES:
            results = []
            raw_results = []
            for attempt, seed in enumerate(manifest['seeds']):
                raw = work/f'{name}-{mode}-{attempt}.csv'
                with (work/f'{name}-{mode}-{attempt}.log').open('w') as log:
                    subprocess.run([str(binary), str(work/(name+'.qca')), str(options), str(seed), str(raw)],
                                   check=True, stdout=log, stderr=log, env={**os.environ, 'LC_ALL':'C'}, timeout=120)
                log_text = (work/f'{name}-{mode}-{attempt}.log').read_text()
                counts = re.search(r'Simulation found (\d+) inputs (\d+) outputs (\d+) total cells', log_text)
                expected_counts = [sum(c['role'] == role for c in maps[name]) for role in ('QCAD_CELL_INPUT', 'QCAD_CELL_OUTPUT')] + [len(maps[name])]
                if not counts or list(map(int, counts.groups())) != expected_counts or 'CRITICAL' in log_text or 'does not exist' in log_text:
                    raise RuntimeError(f'{name}: upstream parser dropped cells or emitted critical diagnostics')
                raw_results.append(raw.read_bytes())
                results.append(canonical_csv(raw, maps[name], samples))
            if not raw_results[0] == raw_results[1] == raw_results[2] or not results[0] == results[1] == results[2]:
                raise RuntimeError(f'{name}/{mode}: not byte repeatable/seed independent')
            target = FIXTURES/f'{name}-c-{mode}.csv'
            if portable_check:
                portable_compare(target.read_bytes(), results[0], maps[name], samples, f'{name}/{mode}')
            elif check:
                if target.read_bytes() != results[0]:
                    raise RuntimeError(f'stale fixture: {target}')
            else:
                target.write_bytes(results[0])
            manifest['fixtures'][name]['results'][mode] = hashlib.sha256(results[0]).hexdigest()
            print(f'{name}/{mode}: {samples} samples, repeated/seed-independent bytes OK')
    data = (json.dumps(manifest, indent=2, sort_keys=True)+'\n').encode()
    target = FIXTURES/'provenance.json'
    if portable_check:
        portable_provenance(saved_manifest, manifest)
    elif check:
        if target.read_bytes() != data:
            raise RuntimeError('stale provenance; regenerate explicitly')
    else:
        target.write_bytes(data)
    (work/'environment.txt').write_text(subprocess.check_output(['cc','--version'], text=True)+
        subprocess.check_output(['pkg-config','--modversion','glib-2.0','gobject-2.0'], text=True))

if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    checks = parser.add_mutually_exclusive_group()
    checks.add_argument('--check', action='store_true', help='rebuild and verify without modifying fixtures')
    checks.add_argument('--portable-check', action='store_true',
                        help='read-only numerical check across toolchain environments')
    parser.add_argument('--build-dir', type=pathlib.Path, help='retain generated sources, binaries and logs here')
    args = parser.parse_args()
    if args.build_dir:
        args.build_dir.mkdir(parents=True, exist_ok=True)
        run(args.check, args.build_dir.resolve(), args.portable_check)
    else:
        with tempfile.TemporaryDirectory(prefix='qca-reference-') as tmp:
            run(args.check, pathlib.Path(tmp), args.portable_check)
