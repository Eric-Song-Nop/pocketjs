#!/usr/bin/env python3
"""Plot observed retention samples, without inferring between-sample peaks."""
import csv,gzip,json,sys
from pathlib import Path
import matplotlib
matplotlib.use('Agg')
import matplotlib.pyplot as plt
source,out=map(Path,sys.argv[1:3])
fig,ax=plt.subplots(figsize=(10,4));records=[]
for variant,color in [('solid','#38598b'),('native','#087f8c')]:
 rows=[json.loads(x) for x in gzip.decompress((source/f'{variant}.jsonl.gz').read_bytes()).splitlines()]
 samples=[r for r in rows if r['record_kind']=='retention']
 for r in samples:records.append([variant,r['operation']+1,r['total_live'],*r['domains_live']])
 ax.plot([r['operation']+1 for r in samples],[r['total_live']/1024 for r in samples],marker='.',label=variant,color=color)
ax.set_xlabel('Completed root replacements (10/s)');ax.set_ylabel('Sampled accounted live memory (KiB)')
ax.set_ylim(0,1400);ax.grid(alpha=.2);ax.legend();ax.set_title('Ten-minute lifecycle observation — samples every 100 operations')
fig.text(.5,.02,'Concurrent memory diagnostics. Lines connect samples; collection and runtime shutdown follow this window.',ha='center',fontsize=9)
fig.tight_layout(rect=(0,.05,1,1));fig.savefig(out.with_suffix('.svg'));fig.savefig(out.with_suffix('.png'),dpi=160)
with out.with_suffix('.csv').open('w') as f:
 w=csv.writer(f);w.writerow(['variant','completed_operations','total_live_bytes','js_live_bytes','graph_live_bytes','ui_live_bytes']);w.writerows(records)
