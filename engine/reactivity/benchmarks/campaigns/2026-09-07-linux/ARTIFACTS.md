# Recorded artifacts

All archives extract into one shared directory. Paths below are relative to that directory. Raw nanosecond timestamps are decimal strings. SHA-256 checksums are in [SHA256SUMS](SHA256SUMS). Executable hashes are retained; executables are not distributed.

| Archive | MiB | Contents |
| --- | --- | --- |
| [cpu-raw.tar.gz](cpu-raw.tar.gz) | 0.92 | Combined `cpu/manifest.json` and three original quiet campaigns with raw runs, source snapshots and reports. |
| [inputs-and-pilots.tar.gz](inputs-and-pilots.tar.gz) | 1.87 | `inputs/index.json` maps content-addressed host JS bundles, packs, input masks and build commands to original paths. `pilots/` retains failed and corrected pilot runs; `environment.json` records the host. |
| [memory-raw.tar.gz](memory-raw.tar.gz) | 23.31 | `memory/`: all 21 paired allocator diagnostics and raw snapshots. |
| [supplement-raw.tar.gz](supplement-raw.tar.gz) | 6.48 | `calibration/`, `async/`, `capacity/`, `soak/`, six `load-*` campaigns. Async bundle sources are included. |
| [timing-raw.tar.gz](timing-raw.tar.gz) | 22.68 | `timing/` original 17-case traced campaign; `interactions-timing/` three fixed-viewport cases. |

```sh
sha256sum -c SHA256SUMS
mkdir extracted
for archive in *.tar.gz; do tar -xzf "$archive" -C extracted; done
python3 ../../host/verify-results.py extracted/cpu extracted/memory extracted/timing extracted/interactions-timing extracted/load-*
python3 ../../host/report.py extracted/cpu extracted/memory
python3 ../../host/supplement.py extracted
```

Run these commands from this report directory. Plot generation also needs matplotlib: `plot.py extracted/cpu extracted/memory ratios` and `retention-plot.py extracted/soak retention`. Scripts reside in `../../host/`.

The raw audit checked **2,856 host runs and 1,513,280 transaction records**, including 882 memory-diagnostic shutdowns with zero JS and graph live bytes. Counts include verification passes and exclude the separate async, calibration, capacity and soak experiments. See [validation.json](validation.json). The CPU aggregate references original campaigns rather than inventing one common source revision.

All recorded host bundle and pack hashes resolve to retained inputs. Binary hashes identify the actual historical runner; build commands and source commit/diff snapshots record provenance. Original traced data precedes the quiet-clock and native UI timestamp corrections documented in the main report. Failed pilots are setup/stack-limit diagnostics, not discarded slow observations from formal paired campaigns.
