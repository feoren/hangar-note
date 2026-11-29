# Own measurement: WebView2 memory before and after the levers inside Tauri (2026-11-29)

Own measurement. Machine: Windows 11 Pro 10.0.26300, WebView2 runtime 158.0.4370.x.

## Builds
Both are debug builds (`pnpm tauri build --debug --no-bundle`); the Rust process of a debug build
is larger than in a release build.

- `before`: commit 2056498 with only the isolation for checks added (`HANGAR_NOTE_DATA_DIR`,
  needed to run the probe), none of the memory levers.
- `after`: HEAD f30d4ed, with the levers of the addendum 2026-11-29 of ADR 0010.

## Command
```
py -3 tools/memory_probe.py --exe <exe> --label before
py -3 tools/memory_probe.py --exe <exe> --label after
```
Defaults of the probe: scenarios `S2,S3,S7,S5`, 25 s settle time after the start, one run per
scenario. Each scenario runs in its own notes root and data folder (WebView2 profile included)
under `tests/.tmp/memory/`, removed after the run. Figures are sums over `hangar-note.exe` and
all its child processes, also per process type (`--type=` of the WebView2 processes; `browser`
without one, `app` for `hangar-note.exe`): `WorkingSetSize` and `PrivatePageCount` of
`Win32_Process`, `WorkingSetPrivate` of `Win32_PerfFormattedData_PerfProc_Process`.

Scenarios (from `tools/memory_probe.py`):
- S2: one note on the desktop, started with `open`: the notes area and one sticky note.
- S3: as S2, then the notes area hidden (`WM_CLOSE`), measured 20 s later; the wait before the
  real close set to 3600 s (`HANGAR_NOTE_HUB_CLOSE_AFTER_SECS`), so it does not run out.
- S7: no note on the desktop, so the notes area opens at the start; then hidden, the wait set to
  10 s, measured 40 s after hiding: tray only.
- S5: five notes on the desktop, started without a command: five sticky notes, no notes area.

## Totals in MB (2^20 bytes): working set / private bytes / private working set

| Scenario | before | after |
| --- | --- | --- |
| S2 notes area + 1 sticky note | 453.7 / 238.5 / 116.4 (8 processes) | 453.6 / 231.2 / 114.9 (8 processes) |
| S3 1 sticky note, notes area hidden | 477.9 / 239.3 / 122.8 (8 processes) | 405.8 / 226.7 / 101.0 (8 processes) |
| S7 tray only, wait run out | 404.3 / 213.9 / 105.3 (7 processes) | 37.4 / 6.8 / 4.8 (1 process) |
| S5 5 sticky notes | 682.0 / 339.6 / 194.4 (11 processes) | 676.2 / 329.4 / 187.4 (11 processes) |

## Renderers in MB: count, working set / private bytes / private working set

| Scenario | live windows | before | after |
| --- | --- | --- | --- |
| S2 | 2 | 2, 156.3 / 72.1 / 49.9 | 2, 153.8 / 68.4 / 47.4 |
| S3 | 2 (one hidden) | 2, 164.3 / 74.0 / 52.5 | 2, 99.5 / 64.1 / 33.9 |
| S7 | before 1 (hidden), after 0 | 1, 96.6 / 46.3 / 36.0 | 0 |
| S5 | 5 | 5, 386.7 / 177.9 / 122.6 | 5, 379.5 / 167.8 / 115.6 |

The other WebView2 processes are one each of `browser`, `gpu-process` and `crashpad-handler` and
two of `utility` in every scenario with a WebView, whatever the number of windows.

## before.json (complete)
```json
[
  {
    "scenario": "S2",
    "label": "before",
    "work": "tests\\.tmp\\memory\\before-S2-20261129-110425",
    "processes": 8,
    "total": {
      "working_set": 475779072,
      "private_bytes": 250097664,
      "private_working_set": 122028032
    },
    "by_type": {
      "app": {
        "count": 1,
        "working_set": 45654016,
        "private_bytes": 7757824,
        "private_working_set": 5455872
      },
      "browser": {
        "count": 1,
        "working_set": 113283072,
        "private_bytes": 35454976,
        "private_working_set": 27131904
      },
      "renderer": {
        "count": 2,
        "working_set": 163926016,
        "private_bytes": 75649024,
        "private_working_set": 52293632
      },
      "utility": {
        "count": 2,
        "working_set": 61374464,
        "private_bytes": 20221952,
        "private_working_set": 9965568
      },
      "gpu-process": {
        "count": 1,
        "working_set": 80953344,
        "private_bytes": 108244992,
        "private_working_set": 25505792
      },
      "crashpad-handler": {
        "count": 1,
        "working_set": 10588160,
        "private_bytes": 2768896,
        "private_working_set": 1675264
      }
    }
  },
  {
    "scenario": "S3",
    "label": "before",
    "work": "tests\\.tmp\\memory\\before-S3-20261129-110453",
    "processes": 8,
    "total": {
      "working_set": 501092352,
      "private_bytes": 250949632,
      "private_working_set": 128806912
    },
    "by_type": {
      "app": {
        "count": 1,
        "working_set": 39612416,
        "private_bytes": 7753728,
        "private_working_set": 5636096
      },
      "browser": {
        "count": 1,
        "working_set": 125145088,
        "private_bytes": 39038976,
        "private_working_set": 28930048
      },
      "renderer": {
        "count": 2,
        "working_set": 172244992,
        "private_bytes": 77594624,
        "private_working_set": 55078912
      },
      "utility": {
        "count": 2,
        "working_set": 61595648,
        "private_bytes": 21368832,
        "private_working_set": 10043392
      },
      "gpu-process": {
        "count": 1,
        "working_set": 82927616,
        "private_bytes": 101412864,
        "private_working_set": 26886144
      },
      "crashpad-handler": {
        "count": 1,
        "working_set": 19566592,
        "private_bytes": 3780608,
        "private_working_set": 2232320
      }
    }
  },
  {
    "scenario": "S7",
    "label": "before",
    "work": "tests\\.tmp\\memory\\before-S7-20261129-110541",
    "processes": 7,
    "total": {
      "working_set": 423940096,
      "private_bytes": 224251904,
      "private_working_set": 110465024
    },
    "by_type": {
      "app": {
        "count": 1,
        "working_set": 37007360,
        "private_bytes": 6909952,
        "private_working_set": 5038080
      },
      "browser": {
        "count": 1,
        "working_set": 123256832,
        "private_bytes": 32878592,
        "private_working_set": 24350720
      },
      "renderer": {
        "count": 1,
        "working_set": 101273600,
        "private_bytes": 48578560,
        "private_working_set": 37765120
      },
      "utility": {
        "count": 2,
        "working_set": 60809216,
        "private_bytes": 19492864,
        "private_working_set": 9355264
      },
      "gpu-process": {
        "count": 1,
        "working_set": 88080384,
        "private_bytes": 113045504,
        "private_working_set": 32018432
      },
      "crashpad-handler": {
        "count": 1,
        "working_set": 13512704,
        "private_bytes": 3346432,
        "private_working_set": 1937408
      }
    }
  },
  {
    "scenario": "S5",
    "label": "before",
    "work": "tests\\.tmp\\memory\\before-S5-20261129-110648",
    "processes": 11,
    "total": {
      "working_set": 715100160,
      "private_bytes": 356048896,
      "private_working_set": 203870208
    },
    "by_type": {
      "app": {
        "count": 1,
        "working_set": 40501248,
        "private_bytes": 8810496,
        "private_working_set": 6590464
      },
      "browser": {
        "count": 1,
        "working_set": 119844864,
        "private_bytes": 42078208,
        "private_working_set": 32620544
      },
      "renderer": {
        "count": 5,
        "working_set": 405491712,
        "private_bytes": 186527744,
        "private_working_set": 128577536
      },
      "utility": {
        "count": 2,
        "working_set": 61763584,
        "private_bytes": 20660224,
        "private_working_set": 10383360
      },
      "gpu-process": {
        "count": 1,
        "working_set": 76890112,
        "private_bytes": 95207424,
        "private_working_set": 24023040
      },
      "crashpad-handler": {
        "count": 1,
        "working_set": 10608640,
        "private_bytes": 2764800,
        "private_working_set": 1675264
      }
    }
  }
]
```

## after.json (complete)
```json
[
  {
    "scenario": "S2",
    "label": "after",
    "work": "tests\\.tmp\\memory\\after-S2-20261129-110720",
    "processes": 8,
    "total": {
      "working_set": 475643904,
      "private_bytes": 242434048,
      "private_working_set": 120459264
    },
    "by_type": {
      "app": {
        "count": 1,
        "working_set": 43610112,
        "private_bytes": 7446528,
        "private_working_set": 5414912
      },
      "browser": {
        "count": 1,
        "working_set": 121135104,
        "private_bytes": 37658624,
        "private_working_set": 28753920
      },
      "renderer": {
        "count": 2,
        "working_set": 161267712,
        "private_bytes": 71671808,
        "private_working_set": 49729536
      },
      "utility": {
        "count": 2,
        "working_set": 61480960,
        "private_bytes": 20418560,
        "private_working_set": 10145792
      },
      "gpu-process": {
        "count": 1,
        "working_set": 77549568,
        "private_bytes": 102486016,
        "private_working_set": 24743936
      },
      "crashpad-handler": {
        "count": 1,
        "working_set": 10600448,
        "private_bytes": 2752512,
        "private_working_set": 1671168
      }
    }
  },
  {
    "scenario": "S3",
    "label": "after",
    "work": "tests\\.tmp\\memory\\after-S3-20261129-110752",
    "processes": 8,
    "total": {
      "working_set": 425537536,
      "private_bytes": 237760512,
      "private_working_set": 105857024
    },
    "by_type": {
      "app": {
        "count": 1,
        "working_set": 39567360,
        "private_bytes": 7614464,
        "private_working_set": 5615616
      },
      "browser": {
        "count": 1,
        "working_set": 120889344,
        "private_bytes": 36921344,
        "private_working_set": 28192768
      },
      "renderer": {
        "count": 2,
        "working_set": 104345600,
        "private_bytes": 67227648,
        "private_working_set": 35512320
      },
      "utility": {
        "count": 2,
        "working_set": 61333504,
        "private_bytes": 20197376,
        "private_working_set": 9977856
      },
      "gpu-process": {
        "count": 1,
        "working_set": 79876096,
        "private_bytes": 102113280,
        "private_working_set": 24367104
      },
      "crashpad-handler": {
        "count": 1,
        "working_set": 19525632,
        "private_bytes": 3686400,
        "private_working_set": 2191360
      }
    }
  },
  {
    "scenario": "S7",
    "label": "after",
    "work": "tests\\.tmp\\memory\\after-S7-20261129-110840",
    "processes": 1,
    "total": {
      "working_set": 39211008,
      "private_bytes": 7114752,
      "private_working_set": 5066752
    },
    "by_type": {
      "app": {
        "count": 1,
        "working_set": 39211008,
        "private_bytes": 7114752,
        "private_working_set": 5066752
      }
    }
  },
  {
    "scenario": "S5",
    "label": "after",
    "work": "tests\\.tmp\\memory\\after-S5-20261129-110947",
    "processes": 11,
    "total": {
      "working_set": 709079040,
      "private_bytes": 345440256,
      "private_working_set": 196497408
    },
    "by_type": {
      "app": {
        "count": 1,
        "working_set": 40439808,
        "private_bytes": 8876032,
        "private_working_set": 6615040
      },
      "browser": {
        "count": 1,
        "working_set": 119578624,
        "private_bytes": 41652224,
        "private_working_set": 32231424
      },
      "renderer": {
        "count": 5,
        "working_set": 397885440,
        "private_bytes": 175919104,
        "private_working_set": 121253888
      },
      "utility": {
        "count": 2,
        "working_set": 63619072,
        "private_bytes": 20877312,
        "private_working_set": 10616832
      },
      "gpu-process": {
        "count": 1,
        "working_set": 76947456,
        "private_bytes": 95342592,
        "private_working_set": 24100864
      },
      "crashpad-handler": {
        "count": 1,
        "working_set": 10608640,
        "private_bytes": 2772992,
        "private_working_set": 1679360
      }
    }
  }
]
```
