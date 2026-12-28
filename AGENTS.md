# Shellite

Read [DESIGN.md](docs/DESIGN.md) and [CONTRIBUTING.md](CONTRIBUTING.md) before changing code.
The shell and the file manager in `files/` are separate Cargo workspaces. Follow the
local instructions for the component you edit. Keep the hand formatting in `files/`.

## Performance is a permanent requirement

Every feature must preserve responsiveness and keep idle work close to zero.
Before merging a runtime change, compare the affected paths against the base revision
on the same Windows machine. Record the measurements, any trade-offs and what remains
untested in the pull request. Investigate repeatable regressions before merging.
Keep the following targets visible even when the baseline already misses them.

| Metric | Target |
| --- | --- |
| Idle CPU across Shellite processes | Approximately 0% |
| Private memory per open file manager window | Under 10 MB |
| Open an ordinary local folder (20 files) | Under 50 ms |
| Open a large local folder (5,000 files) | Under 100 ms |
| Disk activity caused by Shellite while idle | Zero reads and writes |
| Git processes started or kept running by Shellite while idle | Zero |

Prefer event-driven updates. Stop work for hidden or obsolete views, bound background
tasks and keep disk and Git operations off the UI thread. Preserve correct refresh,
navigation, accessibility and desktop recovery when optimizing.

### How to check

- Compare release builds with identical settings and files. Separate new processes,
  preloaded windows and navigation inside an existing window. Measure until the
  expected list is visible. Report the median of repeated runs and flag outliers.
- For new windows, run the following from the repository root with two separate
  release executables. The example uses a private desktop and temporary local files.

  ```text
  cargo run --locked -p smooth-platform --example measure_folders -- <base.exe> <candidate.exe>
  ```

- The example measures the visible process after 5 seconds of settling and 12 seconds
  of idle time. It also checks file creation and deletion. Use `--open-only` before
  the paths for a longer opening series. Its `private_mib` uses MiB. Convert to bytes
  before comparing with the 10 MB budget.
- Check the whole shell separately with zero, one and several windows. Include the
  preloaded process and helpers. Report the idle baseline and the cost per additional
  window. Check disk reads, writes and Git process starts with a Windows trace.
  The example's `other_io` counter alone cannot establish disk inactivity.

### In the README

The README shows how every big version (0.1, 0.2, 0.3 and so on) does against Windows, one column each.
[CONTRIBUTING.md](CONTRIBUTING.md#making-a-release) says how. Two things are easy to get wrong:

- Never put numbers of different sittings in one table. Measure Windows and all versions again, on an idle computer.
- Keep the rows where Windows wins, and say so when a version has not been measured.
