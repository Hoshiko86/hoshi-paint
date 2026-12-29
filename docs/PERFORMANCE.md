# CPU rendering baseline

This benchmark compares direct rendering with the composite tile cache described
in [ADR 0013](adr/0013-incremental-canvas-rendering.md). Run it from the
repository root.

```sh
cargo run -p hoshi-controller --example render_profile --release --locked
```

The optional argument after `--` sets the repetitions per workload (default
30). Use `-- 1` without `--release` for a quick debug run. Each line reports
the sample count, nearest-rank p50 and p95, and maximum, in milliseconds.
There is no timing threshold. The default run can take tens of minutes
because each stroke sample renders 200 frames.

The benchmark constructs a 1024×1024 document with two layers and a 2048×2048
document with eight layers. Each layer contains three large semi-transparent
rectangles and two brush strokes at deterministic coordinates. Document
construction is outside the timed intervals. Viewport renders use a 1600×1000
logical viewport at device scale 1.0.

| Workload | One timed sample |
| --- | --- |
| `full_refresh_1mp` | Produce a 1024×1024 whole-document preview via `thumbnail_into`. |
| `viewport_2048x8` | Render the top-left viewport at 100% zoom via `render_viewport_into`. |
| `pan_step_2048x8` | Shift the viewport 32 pixels left, then render at 100% zoom. Restore the starting view between samples. |
| `zoomed_out_2048x8` | Render with the document already fitted to the window. |
| `stroke_200_2048x8` | Run 200 brush moves and render after each one. The reported time is for all 200 updates. Pointer-down, stroke commit, and undo occur outside the timed interval. |
| `undo_2048x8` | Undo a freshly committed 200-move brush stroke and render once. Stroke preparation occurs outside the timed interval. |

The times cover CPU compositing, RGBA buffer generation, and the controller
operations listed above. They exclude windowing, OS input, GPU upload, and
display latency. The existing CI lint job compiles the controller example
through Clippy's `--all-targets`. The smoke table dispatches only native
desktop examples, so it has no entry for this benchmark.

## Tool timings and the nightly trend

`tool_profile` times the owner's most used actions, one step at a time, on
the same 2048×2048 × 8-layer document, with a cached 1600×1000 view:

```sh
cargo run -p hoshi-controller --example tool_profile --release --locked
```

Add `-- --json` for the result `scripts/health.py speed` stores. It refuses
to run in a debug build, and it takes well under a minute. The `Speed trend`
workflow runs it every night on a shared GitHub runner, and the dashboard's
Tool speed card shows each action against its 7-night median. Those numbers
are advisory, because shared runners vary by 20–30 % from run to run. When
comparing a change, build `main` and the branch one after the other on the
same machine and run each twice; numbers from different runs or machines
aren't comparable.

## Results

Each cell reports p50 / p95 in milliseconds. Reference hardware measurements
are tracked in [#12](https://github.com/Hoshiko86/hoshi-paint/issues/12).

| Environment | Samples | Full refresh | Viewport | Pan | Fit | 200-move stroke | Undo |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Codex Cloud Linux (not the reference hardware, see #12) | 2 | 111.071 / 118.807 | 495.555 / 560.093 | 513.057 / 522.695 | 297.253 / 308.162 | 82899.451 / 120570.962 | 337.445 / 339.385 |

## Desktop composite cache

The desktop reuses committed tiles across renders and evicts the least recently
used tiles to keep each document's cached pixels within one quarter of the
global memory budget.

Both rows below come from the same Codex Cloud Linux release run with
`-- 2` while other builds were running. With two samples, p50 / p95 are the
lower and higher times in milliseconds. Filling the cache can be expensive,
especially when fitting the entire document into the viewport.

| Renderer | Samples | Full refresh | Viewport | Pan | Fit | 200-move stroke | Undo |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Direct | 2 | 90.691 / 94.070 | 561.750 / 613.453 | 527.224 / 590.021 | 315.399 / 344.247 | 93971.833 / 125530.394 | 495.981 / 513.874 |
| Cached | 2 | 5.725 / 93.324 | 7.309 / 557.285 | 7.022 / 7.404 | 35.089 / 842.738 | 14086.341 / 14102.194 | 7.608 / 7.696 |
