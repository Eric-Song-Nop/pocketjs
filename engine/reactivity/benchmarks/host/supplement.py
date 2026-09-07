#!/usr/bin/env python3
"""Summarize supplementary latency/retention experiments from their raw data."""
import json,gzip,statistics,sys,math
from pathlib import Path
root=Path(sys.argv[1]);lines=['# Supplementary measurements','']
cal=json.loads((root/'calibration/results.json').read_text())
lines+=['## Incremental instrumentation calibration','','Changes in whole-window CPU with trace timestamps/counters enabled. Common workload callback paths remain in both configurations. Negative values show run noise; these are not costs to subtract.','','| Case | Solid | Native |','| --- | --- | --- |']
for name in ['fanout','list','untracked']:
 values=[]
 for variant in ['solid','native']:
  changes=[]
  for pair in range(10):
   d={r['trace']:int(r['cpu_ns']) for r in cal['runs'] if r['name']==name and r['variant']==variant and r['pair']==pair}
   changes.append(100*(d[1]/d[0]-1))
  values.append(statistics.median(changes))
 lines.append(f'| {name} | {values[0]:+.2f}% | {values[1]:+.2f}% |')
lines+=['','The 3% pilot target was not met. Primary CPU results use quiet whole-window measurement; traced data is response/component diagnostics. Small traced differences do not establish a migration decision.']
a=json.loads((root/'async/manifest.json').read_text())
lines+=['','## Standalone async host','','Wall-clock time to completion of the existing observer body. No network or production UI timing is included. Each variant has 12,000 measured operations per case.','','| Case | Median of per-run response p95, Solid → native (µs) |','| --- | --- |']
for name in ['resource','deferred','transition']:
 q=[]
 for variant in ['solid','native']:
  vals=[]
  for r in a['runs']:
   if r['name']==name and r['variant']==variant:
    raw=json.loads(gzip.decompress((root/'async'/r['raw']).read_bytes()))
    samples=sorted(raw['response_us']);vals.append(samples[int(.95*len(samples))-1])
  q.append(statistics.median(vals))
 lines.append(f'| {name} | {q[0]:.2f} → {q[1]:.2f} |')
c=json.loads((root/'capacity/results.json').read_text())
lines+=['','## Fixed-budget capacity diagnostic','',f"Budget: p95 transaction CPU ≤ {c['plan']['cpu_p95_us']} µs and accounted peak ≤ {c['plan']['memory_bytes']} bytes. These are example desktop budgets.",'']
for variant,r in c['capacity'].items():lines.append(f"- {variant}: candidate fan-out {r['candidate']}, next tested point {r['next']}, confirmation passed: {r['confirmed']}.")
lines+=['','An unconfirmed candidate is not a measured capacity advantage. Search and confirmation samples remain in `capacity/results.json` and the raw records.']
lines+=['','## Paced input','','All events execute; no coalescing or input dropping. The producer runs outside JS. Each input is assigned a phase against a 60 Hz frame clock. These short runs support p95 exploration; their sample count is insufficient for a published p99.','','| Case / rate / burst | Ingress-to-settlement p95 Solid → native (ms) | Ingress-to-UI p95 Solid → native (ms) |','| --- | --- | --- |']
for d in sorted(root.glob('load-*')):
 m=json.loads((d/'manifest.json').read_text());assert m['status']=='complete'
 q=[];u=[]
 for variant in ['solid','native']:
  rs=[r for r in m['runs'] if r['trace']!=2 and r['variant']==variant]
  q.append(statistics.median(r['metrics']['response_p95_us'] for r in rs)/1000)
  us=[r['metrics']['ui_p95_us'] for r in rs if r['metrics']['ui_p95_us'] is not None]
  u.append(statistics.median(us)/1000 if us else None)
 ui='—' if u[0] is None else f'{u[0]:.2f} → {u[1]:.2f}'
 lines.append(f"| {d.name.removeprefix('load-')} | {q[0]:.2f} → {q[1]:.2f} | {ui} |")
lines+=['','| Case | Producer lateness p95 Solid → native (µs) | Frame-sampled maximum queue Solid → native |','| --- | --- | --- |']
for d in sorted(root.glob('load-*')):
 m=json.loads((d/'manifest.json').read_text());late=[];queue=[]
 for variant in ['solid','native']:
  rs=[r for r in m['runs'] if r['trace']!=2 and r['variant']==variant];vals=[]
  for r in rs:
   rows=[json.loads(x) for x in gzip.decompress((d/r['raw']).read_bytes()).splitlines()]
   times=sorted((int(x['ingress'])-int(x['planned']))/1000 for x in rows if x['record_kind']=='transaction')
   vals.append(times[math.ceil(.95*len(times))-1])
  late.append(statistics.median(vals));queue.append(statistics.median(r['summary']['max_queue'] for r in rs))
 lines.append(f'| {d.name.removeprefix("load-")} | {late[0]:.2f} → {late[1]:.2f} | {queue[0]:g} → {queue[1]:g} |')
lines+=['','Producer lateness is actual ingress minus planned arrival. Queue depth is sampled at frame admission, not a continuous high-water mark. Entries are medians across runs.']
lines+=['','## Ten-minute lifecycle retention','','Each variant runs 6,000 root replacements at ten operations/second. Processes run concurrently; CPU/latency are not compared. Samples capture requested live bytes every 100 operations, before diagnostic collection.','','| Variant | First / last sample live (KiB) | Maximum sampled live (KiB) | Post-collection live (KiB) | JS / graph after shutdown (bytes) |','| --- | --- | --- | --- | --- |']
for variant in ['solid','native']:
 rows=[json.loads(x) for x in gzip.decompress((root/'soak'/f'{variant}.jsonl.gz').read_bytes()).decode().splitlines()]
 samples=[r['total_live'] for r in rows if r['record_kind']=='retention']
 collected=next(r['total_live'] for r in rows if r.get('phase')=='collected')
 shut=next(r for r in rows if r.get('phase')=='shutdown')['domains']
 lines.append(f'| {variant} | {samples[0]/1024:.1f} / {samples[-1]/1024:.1f} | {max(samples)/1024:.1f} | {collected/1024:.1f} | {shut[0]["live"]} / {shut[1]["live"]} |')
lines+=['','Sample endpoints need not match because collection occurs during normal execution. The raw curve and diagnostic collection distinguish bounded accumulation from retained roots. UI framebuffer capacity remains after shutdown and is reported separately.']
(root/'SUPPLEMENT.md').write_text('\n'.join(lines)+'\n')
