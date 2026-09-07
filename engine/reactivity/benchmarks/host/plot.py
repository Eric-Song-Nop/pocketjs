#!/usr/bin/env python3
"""Standalone report figure; requires matplotlib, never runs during timing."""
import json,sys,statistics
from pathlib import Path
import matplotlib
matplotlib.use('Agg')
import matplotlib.pyplot as plt
cpu_dir,mem_dir,out=map(Path,sys.argv[1:4])
effects=json.loads((cpu_dir/'effects.json').read_text())
m=json.loads((mem_dir/'manifest.json').read_text())
labels=[f"{x['case'][0]} / {x['case'][1]}" for x in effects]
ratios=[x['cpu_ratio'] for x in effects]
lo=[x['cpu_ratio']-x['cpu_ci'][0] for x in effects]
hi=[x['cpu_ci'][1]-x['cpu_ratio'] for x in effects]
mem=[]
for x in effects:
 name,size,mode=x['case'];rs=[r for r in m['runs'] if r['name']==name and r['size']==size and r['trace']!=2]
 vals={v:{r['pair']:next(q['total_peak'] for q in r['memory'] if q['phase']=='active') for r in rs if r['variant']==v} for v in ['solid','native']}
 mem.append(statistics.median(vals['native'][p]/n for p,n in vals['solid'].items()))
fig,axes=plt.subplots(1,2,figsize=(11,8),sharey=True)
y=range(len(labels))
axes[0].errorbar(ratios,y,xerr=[lo,hi],fmt='o',color='#087f8c',capsize=3)
axes[1].scatter(mem,y,color='#38598b')
for ax in axes:
 ax.set_xlim(min(min(x['cpu_ci'][0] for x in effects),min(mem),.9)-.05,max(max(x['cpu_ci'][1] for x in effects),max(mem),1.1)+.05)
 ax.axvline(1,color='#777777',linestyle='--',linewidth=1)
 ax.grid(axis='x',alpha=.2);ax.set_xlabel('Native / Solid (lower is better)')
axes[0].set_yticks(list(y),labels);axes[0].invert_yaxis()
axes[0].set_title('Whole replay CPU\nPaired median with 95% bootstrap CI')
axes[1].set_title('Concurrent accounted memory peak\nSeparate allocator diagnostic')
fig.suptitle('QuickJS + native software UI — Linux i7-8665U',fontsize=14)
fig.text(.5,.015,'20 pairs per case; 480×272; 2 MiB QuickJS stack ceiling. No device or display-presentation claim.',ha='center',fontsize=9)
fig.tight_layout(rect=(0,.04,1,.96));fig.savefig(out.with_suffix('.svg'));fig.savefig(out.with_suffix('.png'),dpi=160)
