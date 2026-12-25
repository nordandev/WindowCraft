<!-- Made by Nordan -->
# WindowCraft 2.2.6 performance review

The times for the fixed workload add up to 2,457.62 ms in WindowCraft 2.2.6, down from 4,495.18 ms in 2.2.5. That gives 82.9% higher throughput and 45.3% less time for this mix of operations. The gain varies by hardware and action.

## What the comparison covers

The baseline is WindowCraft 2.2.5 at `228dd194`. The timing runs used the 2.2.6 candidate before the last change to Extensions. The final build skips scanning installed extensions when starting on another page and waits for the current scan before enabling extension actions. The figures below describe the measured build. The host benchmarks used the same Windows 11 Pro x64 host, build 26300.10251, with a Core i5-9400F, 16 GiB of RAM and a GeForce RTX 2060. The launch test used Windows 11 x64 in Hyper-V on the same host. WCTest was saved for the host benchmarks. No build was running during the timed comparison.

The review covered symbol use and direct dependencies across 131 Rust files in six crates. Manual review focused on startup, the UI event loop, filesystem access, background jobs and rollback. Every direct production dependency had a use. Two existing transitive dependencies are now also direct test dependencies so the benchmark can draw into reusable surfaces.

## Workload and scoring

Each comparison runs the following fixed set of work. The time in each row is in milliseconds. Dividing the old time by the new time gives the throughput ratio. A ratio of 1.5 means 50% more work per second, or one third less time for the same work.

- For each renderer, at each of 100% and 150% scaling, rebuild and redraw each of the nine pages once, send one wheel event and force a full redraw on each page, then open the Applications inspector. Include the initial response and every animation frame until the panel settles. The panel clock advances 16 ms per frame in both versions. The page entrance and pointer highlights still use wall time. Updates, Time Machine, Inspector and Extensions fit the viewport in this test. They get the full redraw even when the wheel does not move the page.
- Enter ten queries, clear search and lay out each result. Route 100 pointer moves and check hit testing. These are separate from drawing.
- Match 400 installed programs, load the English catalog and run the Polish startup path. Open an existing history, read sessions and drift, read the largest session and detect the applied settings. Apply 46 tweaks to 107 targets in a sandbox, undo one change, then roll back the rest. Scan 4,000 files.
- Start the GUI once in WCTest and wait for the painted Applications page. The launch timing is a separate VM measurement. It includes catalog and history initialization. The separate engine timings exercise those operations again.

The total combines separate measurements on a host and a VM. Software rendering accounts for most of the time. No single session uses both renderers, so the results below also show each configuration separately.

## Results

The host measurements use four runs per version. A means 2.2.5 and B means 2.2.6. Each run starts fresh processes for Direct3D 12, software rendering and engine work, in that order. The first block runs A, B, B, A and the second runs B, A, A, B. The table shows arithmetic means of the four run times. The launch figure is the median of 20 measurements per version in WCTest.

| Work | 2.2.5 (ms) | 2.2.6 (ms) | Speedup |
| --- | ---: | ---: | ---: |
| Software frames | 3648.65 | 1835.60 | 1.99x |
| Direct3D 12 frames | 195.82 | 125.72 | 1.56x |
| Typing and pointer input | 32.05 | 12.27 | 2.61x |
| Engine and installed versions | 285.16 | 197.53 | 1.44x |
| Warm launch to page content in WCTest | 333.50 | 286.50 | 1.16x |
| Total | 4495.18 | 2457.62 | 1.83x |
| Total without opening the inspector | 1517.19 | 970.81 | 1.56x |

The two blocks gave 1.84x and 1.82x including the same launch medians. A file search overlapped the first GPU test in a preliminary block. We repeated the whole block in reverse version order. The preliminary block gave 1.83x. Including all three blocks gives 1.83x.

### How the choice of work affects the result

Software drawing accounts for 81.2% of the old total and 74.7% of the new one. Leaving out the inspector opening gives 56.3% higher throughput. Giving each of the five groups equal weight and taking the geometric mean of their speedups gives 1.69x.

Counting input and engine work alongside one renderer gives 1.94x in software and about 1.5x with Direct3D 12. These host comparisons exclude startup. Adding the VM launch gives 1.84x for software. Applying the same launch times to the Direct3D 12 results would give 1.36x. That last calculation only shows how much the result depends on startup. WCTest uses software graphics, and we did not time a launch on a physical GPU.

The two software blocks gave 1.95x and 1.93x. The two Direct3D 12 blocks gave 1.57x and 1.49x, or 1.53x combined. The preliminary Direct3D 12 block also gave 1.49x. Including it gives 1.52x across all three blocks. These results do not establish a minimum 50% gain with Direct3D 12.

Opening the inspector once at each scale accounted for 90% of Direct3D 12 frame time in 2.2.5. At 100% scaling it took 111 ms in run A5 and 75 to 77 ms in the other three runs. We kept A5. Omitting it would change the speedup for Direct3D 12 frames alone from 1.56x to 1.49x and the host result with input and engine work from 1.53x to 1.52x. Omitting the inspector from both versions gives 1.20x for the remaining Direct3D 12 frames and 1.49x with input and engine work.

## Rendering

Each pair below shows 2.2.5 and 2.2.6 times in milliseconds, in that order. Opening the inspector includes the first response and all 34 animation frames.

| Renderer and scale | Rebuild, 9 pages | Wheel and redraw, 9 pages | Open inspector, 35 frames | Speedup for the set |
| --- | ---: | ---: | ---: | ---: |
| Software, 100% | 137.05 / 74.61 | 151.94 / 82.30 | 951.62 / 466.54 | 1.99x |
| Software, 150% | 260.56 / 142.29 | 297.28 / 158.95 | 1850.21 / 910.91 | 1.99x |
| Direct3D 12, 100% | 5.12 / 4.21 | 3.96 / 3.54 | 84.42 / 47.69 | 1.69x |
| Direct3D 12, 150% | 5.85 / 4.60 | 4.74 / 4.02 | 91.74 / 61.67 | 1.46x |

Each page entry adds one rebuild and one redraw after a wheel event. These values use the printed medians rounded to hundredths of a millisecond. The totals above use the more precise sums from the benchmark.

| Page | CPU 100% | CPU 150% | GPU 100% | GPU 150% |
| --- | ---: | ---: | ---: | ---: |
| Applications | 57.63 / 26.36 | 118.30 / 54.79 | 1.87 / 1.03 | 2.05 / 1.11 |
| Tweaks | 58.55 / 30.66 | 121.09 / 58.46 | 1.11 / 1.03 | 1.31 / 1.16 |
| System | 42.70 / 24.75 | 75.30 / 43.13 | 1.14 / 1.04 | 1.33 / 1.21 |
| Updates | 16.55 / 10.79 | 30.58 / 20.71 | 0.83 / 0.76 | 1.00 / 0.87 |
| ISO Studio | 43.40 / 22.34 | 79.72 / 41.68 | 1.20 / 1.11 | 1.39 / 1.26 |
| Time Machine | 10.89 / 7.21 | 22.95 / 15.19 | 0.65 / 0.61 | 0.78 / 0.68 |
| Inspector | 11.43 / 7.58 | 23.82 / 15.96 | 0.71 / 0.63 | 0.83 / 0.69 |
| Extensions | 11.48 / 7.72 | 23.81 / 15.98 | 0.68 / 0.68 | 0.81 / 0.71 |
| Settings | 36.35 / 19.49 | 62.27 / 35.34 | 0.90 / 0.85 | 1.08 / 0.93 |

Giving each page the same weight, the geometric mean of the nine speedups across both scales is 1.72x in software and 1.17x on Direct3D 12. The geometric mean of all 18 page and renderer combinations is 1.42x. These comparisons exclude the inspector animation.

## Individual operations

The two engine blocks gave 1.54x and 1.35x. Applying all 46 tweaks still takes most of the engine time. The blocks gave 1.12x and 0.96x for this operation. The combined 1.04x does not show a consistent improvement. Each change still has a durable recovery record.

The mean of the four median load times for the English catalog rose by 0.016 ms. At 150% scaling the software renderer still takes more than 16.7 ms per full Applications redraw, so a 60 Hz display can miss frames.

Times are in milliseconds. Each column averages the four medians or the four 95th percentiles for one version. A speedup below 1 means that operation took longer. Some rows break down other rows, so adding this table would count some work twice.

| Work | 2.2.5 median | 2.2.6 median | 2.2.5 p95 | 2.2.6 p95 | Speedup |
| --- | ---: | ---: | ---: | ---: | ---: |
| Nonempty query update | 0.419 | 0.088 | 0.559 | 0.103 | 4.79x |
| Ten queries and clear, with layout | 18.778 | 9.623 | 19.296 | 9.791 | 1.95x |
| Clear and return to Applications | 5.048 | 0.085 | 5.402 | 0.133 | 59.35x |
| Rebuild unchanged Applications view | 1.004 | 0.072 | 1.048 | 0.076 | 14.00x |
| Route 100 pointer moves | 13.270 | 2.643 | 13.309 | 2.797 | 5.02x |
| Match 400 installed programs | 11.805 | 1.977 | 11.847 | 2.018 | 5.97x |
| Load English catalog | 0.877 | 0.893 | 0.938 | 0.936 | 0.98x |
| Prepare catalogs for Polish UI | 2.478 | 1.755 | 2.619 | 1.896 | 1.41x |
| Open existing history | 6.364 | 5.477 | 6.979 | 6.432 | 1.16x |
| List sessions and check drift | 2.325 | 2.301 | 2.366 | 2.349 | 1.01x |
| Read the largest session | 0.217 | 0.216 | 0.225 | 0.227 | 1.01x |
| Detect 46 applied tweaks | 1.965 | 1.952 | 2.005 | 1.998 | 1.01x |
| Apply 46 tweaks | 173.973 | 167.120 | 201.334 | 190.861 | 1.04x |
| Undo one change | 3.102 | 2.858 | 3.548 | 3.586 | 1.09x |
| Roll back the rest | 54.515 | 10.709 | 60.695 | 12.421 | 5.09x |
| Scan 4,000 files | 27.537 | 2.268 | 31.415 | 2.569 | 12.14x |
| Software redraw Applications at 100% | 27.997 | 12.420 | 28.367 | 12.732 | 2.25x |
| Software wheel on Applications at 100% | 29.630 | 13.943 | 30.582 | 14.215 | 2.13x |
| Software inspector frame at 100% | 26.280 | 12.865 | 32.875 | 16.285 | 2.04x |
| Software redraw Applications at 150% | 57.928 | 26.042 | 59.433 | 26.850 | 2.22x |
| Software wheel on Applications at 150% | 60.375 | 28.745 | 62.362 | 29.527 | 2.10x |
| Software inspector frame at 150% | 51.115 | 25.227 | 63.420 | 30.155 | 2.03x |
| Direct3D 12 redraw Applications at 100% | 1.180 | 0.502 | 1.242 | 0.525 | 2.35x |
| Direct3D 12 wheel on Applications at 100% | 0.688 | 0.525 | 1.000 | 0.848 | 1.31x |
| Direct3D 12 inspector frame at 100% | 2.022 | 1.057 | 4.815 | 3.205 | 1.91x |
| Direct3D 12 redraw Applications at 150% | 1.258 | 0.545 | 1.403 | 0.557 | 2.31x |
| Direct3D 12 wheel on Applications at 150% | 0.792 | 0.563 | 1.130 | 0.870 | 1.41x |
| Direct3D 12 inspector frame at 150% | 1.897 | 1.032 | 4.455 | 3.507 | 1.84x |

## Launch and search on Windows 11

WCTest used the Polish interface with automatic checks for WindowCraft updates turned off. An initial round just after restoring the VM had one incomplete paint reading. A 2.2.6 window appeared after 7,396 ms, past the 4,000 ms paint timeout measured from launch. The slowest 2.2.5 window in that round took 2,762 ms. We kept the log and repeated the full comparison on the running VM with a 15-second paint timeout measured from window detection. The table covers warm launches only.

We repeated the launch test after two more restores of the same checkpoint, with 11 launches per version after each restore. The first version to launch changed between rounds. All 44 paint checks completed. The slowest window appeared after 4,719 ms for 2.2.5 and 7,802 ms for 2.2.6. We could not isolate the cause of the delay. These separate checks are outside the warm launch table and the combined result.

In each of two rounds, WCTest opened each release executable once to warm up and ten more times to measure. The launch order alternated within each round and reversed in the second round. The guest launched `windowcraft.exe --open apps` with the same profile. A stopwatch started before process creation. The first check looked for a visible window. The next check waited for two reference pixels on the light Applications page, one in the list and one in the page background. This approximates first paint. It does not time the first accepted click or wait for all background tasks.

The guest sampled process CPU time and working set 1.2 seconds after detecting content. It pressed Ctrl+K, waited 180 ms, typed `firefox`, waited 650 ms, pressed Esc and sampled again 750 ms later. Working set includes shared pages. CPU time is cumulative across threads. Each pair below gives the median and p95 of all 20 samples, in that order.

| Metric | 2.2.5 | 2.2.6 |
| --- | ---: | ---: |
| Visible window (ms) | 99.00 / 124.00 | 81.50 / 84.00 |
| Page content (ms) | 333.50 / 376.00 | 286.50 / 349.00 |
| Working set after launch (MiB) | 40.49 / 40.80 | 40.34 / 40.46 |
| Working set after search (MiB) | 43.25 / 43.50 | 43.80 / 44.04 |
| Process CPU time after launch (ms) | 281.25 / 312.50 | 218.75 / 265.63 |
| Additional CPU time through search (ms) | 437.50 / 484.38 | 296.88 / 328.13 |

All 40 measured launches showed both reference pixels. The two versions produced identical search screenshots in each round. The median working set fell by 0.16 MiB after startup and grew by 0.55 MiB after search. The measured x64 GUI executable grew from 18,673,664 to 19,629,056 bytes (5.1%). The final local build after the Extensions change was 19,630,080 bytes.

## Checks on appearance

The two standard render tests generated 30 light and dark screenshots for each version. The 26 outside Settings were byte-identical. On the four Settings images, 43 pixels changed in the final digit of the version.

Another comparison captured nine pages before and after a wheel event on both renderers at both scales. Four pairs showed the entrance animation at different positions with wall time enabled. With motion disabled for this comparison, 64 of 72 pairs were pixel-identical. The other eight differed only in that digit, by 43 pixels at 100% and 82 pixels at 150%. A repeat of the same static check on 2.2.5 produced 72 identical pairs. The timings above used motion throughout.

## Implementation notes

| Area | Work removed or moved off the UI thread | Remaining costs |
| --- | --- | --- |
| Startup | Load settings once, reuse system information and catalog data, discover fonts while opening the catalog and history, and avoid a table creation transaction when the history is current. | The renderer probe and opening the history still happen before the window appears. The final build reads installed extensions in the background when you open Extensions. |
| Applications | Reuse unchanged rows and layouts, shape non-wrapping labels at their natural width and clip them to the row. Move version matching off the UI thread. | The index takes memory after the first query. Search keeps the Applications list until navigation. Changes to the data or available width still trigger layout. |
| Rendering | Remove the invisible background and border of quiet buttons. Optimize GPU text preparation, command submission and font discovery for speed. Use the standard release arithmetic for tiny-skia so the compiler can vectorize pixel blending. | Overflow checks stay enabled in all WindowCraft crates. The rendering profile increases executable size. |
| Input | Skip pointer traversal outside inactive rows, repeated text measurements, redundant redraws and repeated requests for display timing. | Dragging, keyboard navigation and release events still reach active controls. The animation settings are unchanged. |
| Jobs and transfers | Use one taskbar worker per job, write logs off the UI thread and coalesce progress updates. Avoid hashing downloads without an expected digest. | The job waits for its log to finish. Downloads still verify every supplied checksum before replacing the destination and check cancellation on each chunk. |
| Scanning | Use the size and link information in directory listings. Only retain paths to subdirectories. | Directory metadata can lag a write. Deletion checks links independently. |
| Time Machine | Look up a single change by index and clear the tracking rows for fully reverted tweaks in one transaction after a successful rollback. | Snapshot records still reach disk before individual system changes. The schema and the order of restoration are unchanged. |

## Host runs

All times are in milliseconds. The host total excludes the VM launch. The slowest 2.2.6 host run was 1.89x as fast as the fastest 2.2.5 run.

| Run | Software | Direct3D 12 | Input | Engine | Host total |
| --- | ---: | ---: | ---: | ---: | ---: |
| A3 | 3650.94 | 189.94 | 32.08 | 294.70 | 4167.66 |
| B3 | 1837.61 | 123.05 | 12.20 | 194.95 | 2167.81 |
| B4 | 1833.36 | 122.56 | 12.31 | 190.96 | 2159.19 |
| A4 | 3649.80 | 184.23 | 31.97 | 299.74 | 4165.73 |
| B5 | 1840.22 | 129.85 | 12.25 | 190.55 | 2172.86 |
| A5 | 3651.21 | 219.66 | 32.17 | 273.53 | 4176.56 |
| A6 | 3642.64 | 189.45 | 31.98 | 272.67 | 4136.75 |
| B6 | 1831.22 | 127.44 | 12.31 | 213.64 | 2184.61 |

## Repeating the measurements

Build and test each version in release mode. For 2.2.5, first adapt a disposable copy as described below, including the two dependency entries in the `windowcraft-app` section of `Cargo.lock`. Keep the original package versions. Run each benchmark separately when compilation has finished. The default frame benchmark still uses screenshots for comparison with older reports.

```powershell
$env:WINDOWCRAFT_BENCH_RENDERER = "tiny-skia"
cargo test --release --locked -p windowcraft-app --test frame_bench -- --ignored --nocapture --test-threads=1
$env:WINDOWCRAFT_BENCH_RENDERER = "wgpu"
cargo test --release --locked -p windowcraft-app --test frame_bench frame_bench -- --ignored --nocapture --test-threads=1
Remove-Item Env:WINDOWCRAFT_BENCH_RENDERER
cargo test --release --locked -p windowcraft-engine --test performance -- --ignored --nocapture
```

For 2.2.5, use the same test files and the `iced_wgpu` and `tiny-skia` test dependencies from 2.2.6. Both packages already existed in the old dependency graph. In `installed_bench`, initialize the old `InstalledProgram.publisher` field with `String::new()`. Replace the call to `installed_versions` with the original loop over `match_installed`.

```rust
let versions: std::collections::BTreeMap<_, _> = catalog.apps.iter().filter_map(|app| {
    packages::match_installed(app, &programs).map(|p| (app.id.clone(), p.version.clone()))
}).collect();
```

The baseline tests linked against the 2.2.5 release libraries with the original optimization levels, static CRT, overflow checks, one codegen unit and fat LTO. The engine benchmark runs unchanged on both versions. The Polish startup path parses two catalogs in 2.2.5 and localizes a clone in 2.2.6. Both paths check that they produce the same data.

For each renderer, sum the rebuild, wheel and drawer values on both `Frame totals` lines. Add the `Typing sequence` and `100 pointer moves` medians once for input. For the engine, add the `Installed versions` median and the ten engine medians that apply to that version. Use only its own Polish startup row. Average each group over the four runs before adding the median launch time.

The tests discard five warm-ups, then time 60 iterations for reads, page rebuilds, wheel events and input. Database writes use 30 samples. Each GPU surface gets an additional second of warm-up. The page and engine results use nearest-rank medians and p95. The animation time sums actual frame costs from one opening per run, without waiting for the virtual clock. It measures work done during the animation. The duration of the animation seen on screen depends on display timing.

The renderer targets are 1280 by 800 and 1920 by 1200 pixels. Both paths redraw the full surface, bypassing damage tracking, window presentation and vsync. The GPU timer includes CPU submission and waiting for the GPU to finish. Both versions use headless views without Mica or GPU shadows. The test checks for overlays without drawing them. Windowed GPU latency, energy use and long-session memory growth remain unmeasured.

The engine uses a temporary database with 200 earlier sessions, a private registry sandbox and simulated services. Each run checks the restored values, remaining history and drift. The scan checks both the count and total size of 20 directories of 200 files each, 128 bytes per file. It measures a warm scan and excludes deletion. Matching excludes the registry scan and package manager processes. Network transfers, WinGet, DISM, boot, ISO mastering and physical USB writes have no performance measurements here.
