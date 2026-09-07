#!/usr/bin/env python3
"""Recompute per-case paired effects from campaign manifests; stdlib only."""
import json,sys,random,statistics,gzip
from pathlib import Path
import math

def med(xs):
    xs=[x for x in xs if x is not None]
    return statistics.median(xs) if xs else None

def paired_ci(a,b):
    pairs=[(x['seed'],y/x['value']) for x,y in zip(a,b) if x['value'] and y is not None]
    if not pairs:return (None,None,None)
    groups={s:[v for seed,v in pairs if seed==s] for s in sorted({s for s,v in pairs})}
    rng=random.Random(173)
    boots=sorted(med([rng.choice(g) for g in groups.values() for _ in g]) for _ in range(10000))
    return med([p[1] for p in pairs]),boots[249],boots[9749]

def fmt(v):return '—' if v is None else f'{v:.2f}'

def report(directory):
    directory=Path(directory);m=json.loads((directory/'manifest.json').read_text())
    if m['status']!='complete':raise ValueError('Cannot publish an incomplete campaign')
    groups={}
    for r in m['runs']:
        if r['trace']==2:continue
        groups.setdefault((r['name'],r['size'],r['mode']),{}).setdefault(r['variant'],[]).append(r)
    lines=['# QuickJS host campaign results','',f"Configuration: {m['pairs']} paired processes per case, {m['count']} measured operations per process, 100 warm-up operations. Solid {m['solid']}; QuickJS {m['quickjs']}; stack ceiling {m['stack_limit_bytes']} bytes. CPU: {m['cpu']['model']}. Memory instrumentation: {m['memory']}.",'','Ratios are native / Solid; lower is better. Confidence intervals resample process pairs within seed strata (10,000 draws). UI results are property completion, not presentation. App operations are frames.','', '| Case | CPU/op Solid → native (µs) | CPU ratio [95% CI] | Transaction p95 Solid → native (µs) | UI p95 Solid → native (µs) |', '| --- | --- | --- | --- | --- |']
    quiet=all(r['trace']==0 for r in m['runs'] if r['trace']!=2)
    if quiet:
        lines=lines[:5]+['','Quiet whole-window CPU includes frame/tick/render and driver work. No per-operation latency timestamps are collected.','','| Case | Whole-window CPU/op Solid → native (µs) | CPU ratio [95% CI] |','| --- | --- | --- |']
    result=[]
    for key,variants in groups.items():
        a=sorted(variants['solid'],key=lambda r:r['pair']);b=sorted(variants['native'],key=lambda r:r['pair'])
        if len(a)!=m['pairs'] or len(b)!=len(a):raise ValueError('Incomplete pairs')
        metric=lambda rs,k:med([r['metrics'][k] for r in rs])
        cpu_key='total_cpu_us_per_op' if a[0]['trace']==0 else 'cpu_us_per_op'
        vals=[{'seed':r['seed'],'value':r['metrics'][cpu_key]} for r in a]
        ratio,lo,hi=paired_ci(vals,[r['metrics'][cpu_key] for r in b])
        entry={'case':key,'cpu_ratio':ratio,'cpu_ci':[lo,hi],'solid_cpu_us':metric(a,cpu_key),'native_cpu_us':metric(b,cpu_key)}
        lines.append(f"| {key[0]}/{key[1]} {key[2]} | {fmt(entry['solid_cpu_us'])} → {fmt(entry['native_cpu_us'])} | {fmt(ratio)} [{fmt(lo)}, {fmt(hi)}] | {fmt(metric(a,'propagation_p95_us'))} → {fmt(metric(b,'propagation_p95_us'))} | {fmt(metric(a,'ui_p95_us'))} → {fmt(metric(b,'ui_p95_us'))} |")
        if quiet:lines[-1]=f"| {key[0]}/{key[1]} {key[2]} | {fmt(entry['solid_cpu_us'])} → {fmt(entry['native_cpu_us'])} | {fmt(ratio)} [{fmt(lo)}, {fmt(hi)}] |"
        result.append(entry)
    if not quiet:
        lines+=['','| Case | Observer p95 Solid → native (µs) | Admission p95 Solid → native (µs) | Total CPU/op including UI Solid → native (µs) |','| --- | --- | --- | --- |']
        for key,variants in groups.items():
            a,b=variants['solid'],variants['native']
            metric=lambda rs,k:med([r['metrics'][k] for r in rs])
            lines.append(f"| {key[0]}/{key[1]} | {fmt(metric(a,'observer_p95_us'))} → {fmt(metric(b,'observer_p95_us'))} | {fmt(metric(a,'admission_p95_us'))} → {fmt(metric(b,'admission_p95_us'))} | {fmt(metric(a,'total_cpu_us_per_op'))} → {fmt(metric(b,'total_cpu_us_per_op'))} |")
    if m['memory']:
        lines=lines[:5]+['','Allocation diagnostics only: timing fields are not used as comparative performance results.']
        lines+=['','| Case | Concurrent accounted peak Solid → native (KiB) | Post-disposal + GC live Solid → native (KiB) | Allocated bytes/op Solid → native |','| --- | --- | --- | --- |']
        for key,variants in groups.items():
            def mem(v,phase,field):return med([next(x for x in r['memory'] if x['phase']==phase)[field] for r in variants[v]])
            def alloc(v):return med([sum(next(x for x in r['memory'] if x['phase']=='active')['domains'][d]['allocated'] for d in range(3))/m['count'] for r in variants[v]])
            lines.append(f"| {key[0]}/{key[1]} | {mem('solid','active','total_peak')/1024:.1f} → {mem('native','active','total_peak')/1024:.1f} | {mem('solid','collected','total_live')/1024:.1f} → {mem('native','collected','total_live')/1024:.1f} | {alloc('solid'):.0f} → {alloc('native'):.0f} |")
        lines+=['','App disposal is unavailable: its collected figure is live mounted application state. Other post-disposal figures include benchmark closures, native UI caches and framebuffer capacity. These are whole-harness values, not graph-only retained bytes.']
    lines+=['','## Raw data and tail samples','','See `manifest.json` for each compressed `.jsonl.gz` raw file, command line, input masks and identity hashes. Failed pilot runs are separate artifacts, not exclusions from these paired runs. No unrelated cases are pooled.']
    for key,variants in ([] if quiet or m['memory'] else groups.items()):
        counts={v:sum(r['metrics']['completed'] for r in rs) for v,rs in variants.items()}
        lines.append(f"- {key[0]}/{key[1]}: completed samples {counts}; p99 {'eligible by count (correlation still applies)' if min(counts.values())>=10000 else 'insufficient sample count; do not publish as a tail estimate'}.")
    (directory/'REPORT.md').write_text('\n'.join(lines)+'\n')
    (directory/'effects.json').write_text(json.dumps([] if m['memory'] else result,indent=2)+'\n')

if __name__=='__main__':
    for d in sys.argv[1:]:report(d)
