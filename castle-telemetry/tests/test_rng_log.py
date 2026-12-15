import importlib.util
import struct
import tempfile
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location('rng_log', Path(__file__).resolve().parents[1] / 'tools/rng_log.py')
rng = importlib.util.module_from_spec(spec)
spec.loader.exec_module(rng)


class Capture:
    def __init__(self):
        self.rows = []
        self.model = rng.MTState.seeded(12345)
        self.draws = self.calls = self.seeds = 0

    def add(self, kind, fields=None, flags=0, op=0):
        words = [0] * 20
        for key, val in (fields or {}).items():
            words[key] = val
        seq = len(self.rows) + 1
        self.rows.append([seq, seq * 100, 7, op, kind, flags, 10, 77, *words])

    def checkpoint(self):
        self.add(1, {0:self.model.index, 3:12345, 4:0x7fffffff, 5:1, 6:624}, op=1)
        for offset in range(0, 624, 19):
            self.add(2, {0:offset, **{i+1:v for i,v in enumerate(self.model.words[offset:offset+19])}}, op=1)

    def call(self, n):
        self.calls += 1
        before = self.model.index
        flags = rng.SCOPED | rng.ARG_OK | rng.RESULT_OK
        if n is None:
            flags |= rng.UNDEFINED
            tag, bits, bound = 0x80000000, 0, 0
        else:
            flags |= rng.BOUND
            tag, bits, bound = 4, n & 0xffffffff, (n & 0xffffffff) or 1
        draw, result = 0, 0
        if n is not None and bound > 1:
            raw = self.model.next()
            self.draws += 1
            draw, result = 1, (raw & 0x7fffffff) % bound
            self.add(3, {0:raw, 1:before, 2:self.model.index, 5:0x7fffffff, 8:self.draws, 10:1}, flags=rng.SCOPED, op=self.calls)
        self.add(5, {2:tag, 3:bits, 5:4, 6:result, 7:bits, 8:bound, 9:draw,
                     10:before, 11:self.model.index, 14:0x7fffffff, 16:88}, flags=flags, op=self.calls)

    def end(self):
        self.add(8, {0:self.draws, 2:self.calls, 4:self.seeds})

    def bytes(self):
        return rng.HEADER.pack(b'CCTRNG01', 1, 128, 10000000, 123, 0, bytes.fromhex(rng.EXE)) + b''.join(rng.RECORD.pack(*r) for r in self.rows)


class ReaderTests(unittest.TestCase):
    def read(self, capture, data=None):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'test.rng'
            path.write_bytes(capture.bytes() if data is None else data)
            reader = rng.Reader()
            rows = list(reader.records(path))
        return reader, rows

    def complete(self):
        c = Capture()
        c.checkpoint()
        for n in (12, 0, 1, None, -2):
            c.call(n)
        c.add(7, {0:c.model.index, 2:12345, 3:0x7fffffff}, flags=rng.SCOPED)
        c.end()
        return c

    def test_complete_values_state_and_scope(self):
        c = self.complete()
        reader, rows = self.read(c)
        self.assertTrue(reader.summary()['complete'], reader.summary())
        self.assertEqual(reader.checked_calls, 5)
        self.assertEqual(reader.checked_draws, 2)
        self.assertEqual(reader.checked_ticks, 1)
        self.assertEqual(reader.model.snapshot(), c.model.snapshot())
        calls = [r['decoded'] for r in rows if r['kind']=='random_n']
        self.assertEqual(calls[0]['tick'], 7)
        self.assertEqual(calls[-1]['effective_bound'], 0xfffffffe)
        self.assertEqual(calls[-1]['converted_n'], -2)
        self.assertEqual(calls[3]['conversion_source'], 'undefined_bypass')

    def test_output_corruption_is_detected(self):
        c = self.complete()
        next(r for r in c.rows if r[4]==3)[8] ^= 1
        reader, _ = self.read(c)
        self.assertTrue(any('output/post-index' in e for e in reader.errors))
        self.assertFalse(reader.summary()['complete'])

    def test_checkpoint_corruption_is_detected(self):
        c = self.complete()
        c.rows.pop()
        c.checkpoint()
        c.rows[-1][9] ^= 1
        c.end()
        reader, _ = self.read(c)
        self.assertTrue(any('checkpoint mismatch' in e for e in reader.errors))

    def test_gap_and_truncated_tail(self):
        c = self.complete()
        c.rows[36][0] += 1
        reader, _ = self.read(c, c.bytes()[:-2])
        self.assertTrue(any('sequence gap' in e for e in reader.errors))
        self.assertTrue(any('Partial final' in e for e in reader.errors))
        self.assertFalse(reader.summary()['complete'])

    def test_missing_argument_and_concurrency(self):
        for change in ('arg', 'concurrent'):
            c = self.complete()
            row = next(r for r in c.rows if r[4]==5)
            row[5] = row[5] & ~rng.ARG_OK if change=='arg' else row[5] | rng.CONCURRENT
            reader, _ = self.read(c)
            self.assertFalse(reader.summary()['complete'])
            self.assertTrue(reader.warnings)

    def test_incomplete_checkpoint_and_absent_initial_state(self):
        c = Capture()
        c.checkpoint()
        c.rows.pop()
        c.end()
        reader, _ = self.read(c)
        self.assertFalse(reader.summary()['complete'])
        c = Capture()
        c.call(4)
        c.end()
        reader, _ = self.read(c)
        self.assertFalse(reader.summary()['complete'])

    def test_missing_end_and_records_after_end(self):
        c = self.complete()
        c.rows.pop()
        reader, _ = self.read(c)
        self.assertFalse(reader.ended)
        self.assertFalse(reader.summary()['complete'])
        c.end()
        c.add(7, {0:c.model.index}, flags=rng.SCOPED)
        reader, _ = self.read(c)
        self.assertIn('Record after RNG end marker', reader.errors)

    def test_final_warning_counters_even_without_flag(self):
        c = self.complete()
        c.rows[-1][8+6] = 1
        reader, _ = self.read(c)
        self.assertFalse(reader.summary()['complete'])

    def test_index_mismatch_invalidates_reconstructed_state(self):
        for kind, field in [(3,1),(7,0)]:
            c = self.complete()
            next(r for r in c.rows if r[4]==kind)[8+field] = 100
            reader, _ = self.read(c)
            self.assertIsNone(reader.model)
            self.assertTrue(reader.errors)

    def test_initial_descriptor_construction_is_informational(self):
        c = Capture()
        c.add(4, {0:1234567, 1:625, 2:624, 3:0x10c42c}, flags=rng.INITIALIZING)
        c.model = rng.MTState.seeded(1234567)
        c.seeds = 1
        c.call(12)
        c.end()
        c.rows[-1][8+11] = 1
        reader, _ = self.read(c)
        self.assertTrue(reader.summary()['complete'], reader.summary())
        self.assertEqual(reader.initialization_observations, 1)

    def test_initializing_flag_does_not_cover_other_calls(self):
        for changes in ({3:0x12345}, {0:99}, {1:624}, {5:0x10000}):
            c = Capture()
            c.add(4, {0:1234567, 1:625, 2:624, 3:0x10c42c, **changes}, flags=rng.INITIALIZING)
            c.seeds = 1
            c.end()
            c.rows[-1][8+11] = 1
            reader, _ = self.read(c)
            self.assertTrue(reader.errors)
            self.assertFalse(reader.summary()['complete'])

    def test_legacy_constructor_warning_is_not_rewritten(self):
        c = Capture()
        c.add(4, {0:1234567, 1:625, 2:624, 3:0x10c42c}, flags=rng.DESCRIPTOR)
        c.seeds = 1
        c.end()
        c.rows[-1][5] = rng.INCOMPLETE
        c.rows[-1][8+10] = 1
        reader, _ = self.read(c)
        self.assertTrue(reader.legacy_initial_seed)
        self.assertFalse(reader.summary()['complete'])
        self.assertFalse(reader.errors)

    def test_bad_header(self):
        c = Capture()
        with self.assertRaisesRegex(ValueError, 'format'):
            self.read(c, b'BADMAGIC' + c.bytes()[8:])


if __name__ == '__main__':
    unittest.main()
