#!/usr/bin/env python3
"""Audit extracted campaign records against their manifests; stdlib only."""
import gzip
import json
import sys
from pathlib import Path

counts = {'campaigns': 0, 'runs': 0, 'transactions': 0, 'memory_shutdowns': 0}
for directory in map(Path, sys.argv[1:]):
    manifest = json.loads((directory / 'manifest.json').read_text())
    assert manifest['status'] == 'complete', directory
    paired = {}
    for run in manifest['runs']:
        rows = [json.loads(line) for line in gzip.decompress((directory / run['raw']).read_bytes()).splitlines()]
        one = lambda kind: next(row for row in rows if row['record_kind'] == kind)
        assert one('summary') == run['summary'], run['label']
        assert one('oracle') == run['oracle'], run['label']
        tx = [row for row in rows if row['record_kind'] == 'transaction']
        expected_count = int(run['args'][3])
        assert len(tx) == expected_count
        for i, row in enumerate(tx):
            assert row['operation_id'] == i
            assert row['result'] in (0, 1, 2) or run['mode'] == 'app'
            if run['trace']:
                assert int(row['ingress']) <= int(row['dispatch']) <= int(row['settled'])
        if manifest['memory']:
            memory = [row for row in rows if row['record_kind'] == 'memory']
            assert memory == run['memory']
            for sample in memory:
                assert sample['available']
                assert sample['total_live'] == sum(d['live'] for d in sample['domains'])
                assert sample['total_peak'] >= sample['total_live']
            shutdown = next(row for row in memory if row['phase'] == 'shutdown')
            assert shutdown['domains'][0]['live'] == shutdown['domains'][1]['live'] == 0
            counts['memory_shutdowns'] += 1
        key = (run['name'], run['size'], run['mode'], run['pair'], run['trace'])
        assert run['variant'] not in paired.setdefault(key, {})
        paired[key][run['variant']] = run
        counts['runs'] += 1
        counts['transactions'] += len(tx)
    for key, variants in paired.items():
        assert set(variants) == {'solid', 'native'}, key
        a, b = variants['solid'], variants['native']
        assert a['seed'] == b['seed'] and a['pack_sha256'] == b['pack_sha256']
        fields = ['state', 'checksum', 'ui_writes']
        if key[-1] == 2:
            fields.append('framebuffer_hash')
        for field in fields:
            assert a['summary'][field] == b['summary'][field], (key, field)
    counts['campaigns'] += 1
print(json.dumps(counts, indent=2))
