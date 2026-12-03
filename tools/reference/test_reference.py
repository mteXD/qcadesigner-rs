"""Fast infrastructure/fixture tests; regeneration --check exercises the C build."""
import csv
import copy
import hashlib
import json
import pathlib
import tempfile
import unittest
from unittest.mock import patch

from build import UPSTREAM, replace_once
from regenerate import (FIXTURES, NAMES, canonical_csv, labelled_copy,
                        portable_compare, portable_provenance, verify_saved_hashes)


class ReferenceTests(unittest.TestCase):
    def test_exact_patch_guard(self):
        self.assertEqual(replace_once('abc', 'b', 'X'), 'aXc')
        for text in ('ac', 'abbc'):
            with self.assertRaises(RuntimeError):
                replace_once(text, 'b', 'X')
        engine = (UPSTREAM/'bistable_simulation.c').read_text()
        self.assertEqual(engine.count('  //if (options->randomize_cells)\n  // for each layer ...'), 1)
        self.assertEqual(engine.count('stable = (fabs (new_polarization - old_polarization) <= tolerance) ;'), 1)

    def test_mapping_and_fixtures(self):
        manifest = json.loads((FIXTURES/'provenance.json').read_text())
        for name in NAMES:
            with self.subTest(circuit=name), tempfile.TemporaryDirectory() as tmp:
                source = FIXTURES/(name+'.qca')
                before = source.read_bytes()
                mapped = pathlib.Path(tmp)/'labelled.qca'
                mapping = labelled_copy(source, mapped)
                self.assertEqual(mapping, manifest['fixtures'][name]['cells'])
                self.assertEqual(mapping[0]['id'], 'c0001')
                self.assertEqual(source.read_bytes(), before)
                for mode in ('legacy', 'corrected'):
                    path = FIXTURES/f'{name}-c-{mode}.csv'
                    data = canonical_csv(path, mapping, manifest['samples'])
                    self.assertEqual(data, path.read_bytes())
                    self.assertEqual(hashlib.sha256(data).hexdigest(), manifest['fixtures'][name]['results'][mode])

    def test_reject_bad_waveforms(self):
        mapping = [{'id':'c0001', 'role':'QCAD_CELL_INPUT'}]
        with tempfile.TemporaryDirectory() as tmp:
            path = pathlib.Path(tmp)/'bad.csv'
            for data in ('sample,c0001,clock0,clock1,clock2,clock3\n0,nan,1,1,1,1\n',
                         'sample,c0001,c0001,clock1,clock2,clock3\n0,0,0,1,1,1\n'):
                path.write_text(data)
                with self.assertRaises(RuntimeError):
                    canonical_csv(path, mapping, 1)

    def test_convergence_modes_are_distinct(self):
        for name in ('wire', 'majority', 'demux'):
            self.assertNotEqual((FIXTURES/f'{name}-c-legacy.csv').read_bytes(),
                                (FIXTURES/f'{name}-c-corrected.csv').read_bytes())

    def test_portable_comparison(self):
        # Input is deliberately not the first cell/column: roles, not positions.
        mapping = [{'id': 'c0001', 'role': 'QCAD_CELL_OUTPUT'},
                   {'id': 'c0002', 'role': 'QCAD_CELL_INPUT'}]
        header = 'sample,c0001,c0002,clock0,clock1,clock2,clock3\n'
        saved = (header + '0,0.5,-1,1e-22,0,0,0\n').encode()
        def compare(body, schema=header, count=1):
            portable_compare(saved, (schema + body).encode(), mapping, count, 'test/legacy')
        compare('0,0.50000000001,-1,1.000000000001e-22,0,0,0\n')
        cases = [
            ('input', '0,0.5,-0.999999999999,1e-22,0,0,0\n'),
            ('output', '0,0.50000001,-1,1e-22,0,0,0\n'),
            ('clock', '0,0.5,-1,1.00000001e-22,0,0,0\n'),
            ('index', '1,0.5,-1,1e-22,0,0,0\n'),
            ('index spelling', '00,0.5,-1,1e-22,0,0,0\n'),
            ('missing row', ''),
            ('extra row', '0,0.5,-1,1e-22,0,0,0\n1,0.5,-1,1e-22,0,0,0\n'),
            ('width', '0,0.5,-1,1e-22,0,0\n'),
            ('nan', '0,nan,-1,1e-22,0,0,0\n'),
            ('infinity', '0,0.5,-1,inf,0,0,0\n'),
            ('text', '0,bad,-1,1e-22,0,0,0\n'),
        ]
        for label, body in cases:
            with self.subTest(label=label), self.assertRaisesRegex(RuntimeError, 'test/legacy'):
                compare(body)
        for schema in ('', header.replace('c0002', 'c0099'),
                       header.replace('c0002', 'c0001'),
                       header.replace('c0001,c0002', 'c0002,c0001')):
            with self.subTest(schema=schema), self.assertRaises(RuntimeError):
                compare('0,0.5,-1,1e-22,0,0,0\n', schema)
        with self.assertRaisesRegex(RuntimeError, 'sample 0, column c0001.*abs_error=.*limit='):
            compare('0,0.6,-1,1e-22,0,0,0\n')
        with self.assertRaises(RuntimeError):
            portable_compare(saved.replace(b'0.5', b'nan'), saved, mapping, 1)

    def test_portable_provenance_contract(self):
        saved = json.loads((FIXTURES/'provenance.json').read_text())
        generated = copy.deepcopy(saved)
        generated['environment'] = {'compiler': 'another compiler'}
        generated['fixtures']['wire']['results']['legacy'] = 'different generated bytes'
        portable_provenance(saved, generated)
        for key in ('sources', 'options_sha256', 'build', 'samples', 'upstream_commit'):
            altered = copy.deepcopy(generated)
            altered[key] = 'changed'
            with self.subTest(key=key), self.assertRaises(RuntimeError):
                portable_provenance(saved, altered)
        for key in ('cells', 'circuit_sha256'):
            altered = copy.deepcopy(generated)
            altered['fixtures']['wire'][key] = 'changed'
            with self.subTest(key=key), self.assertRaises(RuntimeError):
                portable_provenance(saved, altered)
        verify_saved_hashes(saved)
        saved['fixtures']['wire']['results']['legacy'] = 'corrupt'
        with self.assertRaisesRegex(RuntimeError, 'saved result hash mismatch'):
            verify_saved_hashes(saved)
        with patch('regenerate.digest', return_value='corrupt'):
            with self.assertRaises(RuntimeError):
                verify_saved_hashes(generated)


if __name__ == '__main__':
    unittest.main()
