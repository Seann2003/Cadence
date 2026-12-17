# Local memory checks

## Local observations, December 17, 2026

[Sample JSON](memory-cadence-sample.json) records an already-open packaged Cadence
on macOS 26.6.2 arm64, before the latest UI changes. The median of the last five
of 15 one-second samples was **107.785 MiB combined**. The app measured
25.517 MiB, five helpers 83.034 MiB, and no providers or tools were observed.
The highest combined sample was 107.817 MiB. Shared pages explain the different
sum. Startup and workload were uncontrolled. This is a collector sanity check.

The rebuilt app opened an existing idle task. After visiting the project picker,
15 one-second samples gave a combined median of **114.630 MiB** over the final
five samples and a peak of 114.770 MiB. Six helpers and no active providers or
tools were observed. The workloads and helper counts differ.

## Attempted matched idle check, December 17, 2026

**Inconclusive.** Fresh T3 Code profiles triggered repeated macOS Keychain
dialogs. A waiting dialog can change the startup state and footprint. The
sampler also rejected incomplete process readings on the third T3 launch
and a retry. Testing stopped and all temporary app processes exited. No
Keychain access was granted by the test. Leave those dialogs untouched and
stop the measurement if a system prompt appears. Do not automate retries.

These partial measurements are observations only. The planned three clean
pairs and active-provider workload remain unverified. No memory reduction
claim follows from the numbers.

| Packaged app | Launch | Settled combined MiB | Sampled peak MiB |
| --- | ---: | ---: | ---: |
| Cadence 0.1.0 (ff8d483) | 1 | 86.113 | 86.128 |
| T3 Code Beta 0.1.16 | 1 | 501.023 | 518.726 |
| Cadence 0.1.0 (ff8d483) | 2 | 85.503 | 85.550 |
| T3 Code Beta 0.1.16 | 2 | 534.008 | 680.898 |
| Cadence 0.1.0 (ff8d483) | 3 | 92.566 | 93.972 |

Both apps used separate temporary homes on the same macOS 26.6.2 arm64
machine. The configured window size was 1160 × 780. Each had an empty
project and task list, confirmed from its temporary database. Sampling began
seven seconds after launch and covered 15 one-second readings. Settled
combined memory is the median of the final five. The second T3 launch
included transient tools in its first reading. No providers or tools were
present in the settled samples. T3 logged creation of the window and
backend readiness, but full UI readiness during the dialogs is unknown.

The sampler filtered by the temporary app's root PID and followed its macOS
responsibility group and descendants. Existing app processes and the sampler
were outside these groups but contributed background load. Cadence ran with
four helpers. T3 ran with a separate backend and four or five helpers.
No paid turns were started.

## Release comparison

Use the same Mac, app window size, repository commit and clean task state.
Record both release versions, provider CLI version, model, workload, input sizes,
timings, background load and any attribution uncertainty with the results. Launch
the packaged apps one at a time from Finder. Alternate apps, quitting completely
between launches. Use three fresh launches per app **per scenario**.

Run the sampler in a separate Terminal launched from Finder. A sampler running
inside the measured app would contaminate results and is rejected. Python 3.9+
and macOS system utilities suffice. These commands only observe running apps.
Use `--pid PID` to disambiguate existing packaged app roots. Never launch an
additional T3 profile just to obtain a reading.

```sh
python3 qa/memory.py cadence --scenario idle > /tmp/cadence-idle-1.json
python3 qa/memory.py t3 --scenario idle > /tmp/t3-idle-1.json
# Repeat each with fresh launches and file suffixes 2 and 3.
python3 qa/memory.py compare /tmp/{cadence,t3}-idle-{1,2,3}.json
```

Use matching `--samples`, `--interval` and `--tail` values. The defaults sample
15 times at one-second intervals and settle on the last five. Lengthen the
capture for stress runs. Log workload start and end offsets alongside the JSON.

* **idle** — start at first usable window, same project and no active tasks.
* **solo** — one authorized agent performing the same work in each app, active
  throughout sampling. Avoid concurrent requests. Record provider and tool counts.
* **long** — reopen the same long transcript, scroll to the end of a large diff,
  then hold the view steady for the tail. Record message count and patch bytes.
* **switch** — visit 100 completed conversations while one agent continues in
  the background. Check that its output persists and reopening doesn't relaunch it.
* **cycles** — record a warm baseline, start and confirm stop ten times, then
  wait 60 seconds before the final tail. Compare warm settled values across
  cycles and check the process tree for surviving children after every stop.

The combined metric uses the multi-process `footprint` summary to avoid counting
shared objects twice. Component buckets sum individual processes and can overlap.
Peaks are sampled and may miss brief spikes. The collector combines same-user
parent links and macOS responsible PIDs to include launchd-hosted WebKit helpers.
That lookup is a private macOS API used only in QA. Missing support or a process
exiting during measurement invalidates the capture. Retry failed captures.

Check process membership in Activity Monitor. Detached terminals, shared services,
provider wrappers and short-lived children can evade or confuse attribution.
Use `--extra-pid PID` only for a verified dedicated process alive throughout
sampling. Keep uncertain results inconclusive. Reports exclude process names,
arguments, environment, repository paths and conversation content.

Require lower median **combined** MiB with separated observed ranges at both
idle and solo. Verify attribution and workload equivalence manually even when
`compare` reports a lower range. Investigate increased peaks, sustained growth
after warmup or any surviving children before declaring a pass.

## Offline regression checks

```sh
python3 -B qa/memory_test.py
node qa/memory-ui.cjs
```

The UI check uses local Chrome, Playwright (available via `NODE_PATH` if external),
and esbuild from the development install. Synthetic data exercises scrolling,
selection, resizing, expanding activities and switching views. It measures
mounted DOM rows. Native WebKit memory still needs the release comparison.
