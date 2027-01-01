[中文](<Headless-CI>) · [English](<Headless-CI-en>)

# Headless CI gating

`apistudio-mcp` (or the command-line modes of the main binary besides `--mcp`) provides three headless entry points that bring suites, flows and workspace verification into continuous integration: the workspace is **strictly read-only** during a run (no file writes, no index writes, credentials stay in memory only), and the workspace's Git status is verified unchanged after execution.

## Three entry points

```bash
apistudio-mcp --check-workspace <workspace-dir>            # verify workspace references
apistudio-mcp --list <workspace-dir> [--reporter json]     # list runnable suites / flows / cases
apistudio-mcp --run <workspace-dir> (--suite | --flow | --case) <name|uid> [options...]   # headless run
```

`--check-workspace` exit codes: 0 verified; 1 invalid files or dangling references found; 2 not a workspace or check environment failed to initialize.

## `--run` options

| Option | Meaning |
|---|---|
| `--suite` / `--flow` / `--case` `<name\|uid\|id>` | Run target; the three are **mutually exclusive** |
| `--env` `<name\|uid>` | Select the execution environment; when omitted, each case uses its bound environment — **specify it explicitly**, otherwise cases relying on a workspace environment may fail to resolve variables |
| `--secrets` `<path\|->` | Credential-override JSON; `-` reads from stdin (recommended, keeps credentials off disk) |
| `--var` `k=v` | Runtime variable override / addition, repeatable, applies only to the `--env` selection |
| `--reporter` `console,json,junit,html` | Reporters, comma-separated, default console |
| `--out` `<dir>` | Report output directory, default `apistudio-report/`; files: `junit.xml`, `report.json`, `report.html` |
| `--fail-fast` | Stop on first failure |
| `--timeout` `<ms>` | Override the request timeout |
| `--concurrency` `<n>` | Case concurrency (flows always run serially) |
| `--quiet` | Terse console output (failures and summary only) |

## Three-layer credential injection (highest priority first)

1. **`--secrets` file or stdin**: JSON; object values are scoped by environment name (`"*"` is global), flat key/values override auth fields (`bearer_token` etc.);
2. **Environment-variable injection**: `APISTUDIO_SECRET_<ENV>_<KEY>` (non-alphanumeric characters in names become `_`, alphanumerics are uppercased);
3. **Local encrypted overlay**: reads the desktop app's encrypted credential store; usually absent in CI containers, in which case the layer is skipped.

Missing credentials fail the process with exit code 4 and a itemized list; all credential values stay in memory and every report outlet is masked — they never appear in any output.

## Exit codes

| Exit code | Meaning |
|---|---|
| 0 | All passed |
| 1 | Assertion failure(s) |
| 2 | Broken workspace, invalid files or dangling references |
| 3 | Bad arguments (unknown target/environment, mutually exclusive options, etc.) |
| 4 | Missing credentials or unusable credential override |
| 5 | Execution error (network unreachable, timeout, script sandbox failure) |

## GitHub Actions example

```yaml
- name: API regression gate
  env:
    APISTUDIO_SECRET_CI_TOKEN: ${{ secrets.API_TOKEN }}
  run: |
    apistudio-mcp --run ./api-workspace \
      --suite regression-suite --env ci \
      --reporter junit,html --out apistudio-report
- name: Upload report
  if: always()
  uses: actions/upload-artifact@v4
  with:
    name: apistudio-report
    path: apistudio-report/
```

Key points: `--env ci` selects the environment explicitly so variables resolve; the `junit.xml` from `--reporter junit` is consumable by GitHub Actions test-report panels, and `if: always()` uploads reports even on failure; `APISTUDIO_SECRET_CI_TOKEN` feeds the secret variable `TOKEN` in the `ci` environment from a repository secret, never touching a file.

This repository's own CI dogfoods `--run` against a smoke workspace; workspace verification can gate merges on its own via `--check-workspace`.
