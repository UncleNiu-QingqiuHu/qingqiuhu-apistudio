[中文](<FAQ>) · [English](<FAQ-en>)

# FAQ

## Installation & launch

**Q: Antivirus or Windows warns about an "unknown publisher"?**
The Windows installer and executable are signed with a self-signed root CA that is not in the system trust store by default. Download `QingqiuhuCodeSignRootCA.cer` from the release assets and import it into "Trusted Root Certification Authorities"; skipping this does not affect functionality, only the warning style.

**Q: Does data go to the C drive?**
Not by default — the data folder lives in the `Data` subfolder next to the executable; only when that folder is not writable (e.g. Program Files) does it fall back to the `Data` subfolder under the user-data directory, and the About page shows which mode is active. Note that the request source of truth is in workspace files: the default workspace sits in the data folder's `workspace/` subfolder, and attached or cloned Git workspaces live wherever they were placed.

**Q: Example requests came back after a restart?**
They should not — examples are seeded once on first launch and never regenerate after deletion. If they reappear, the database is a new one (a different data folder was picked).

## Data

**Q: How do I back up or migrate data?**
If you only use the default workspace, copy the whole software folder (including `workspace/`, the `.db` index, `local-secrets/` and the two preference files); if a Git workspace is attached or cloned elsewhere, back up that workspace directory too. Note: credentials cannot be decrypted on another machine and must be re-entered; see [Data & credential security](<Data-and-Credentials-en>).

**Q: Can I recover a deleted request?**
Yes — deletions go to the trash (right side of the status bar), kept 90 days by default, restorable or purgeable; deleting a folder sends its requests to the trash too. Collaborative workspaces are the exception: deletion removes files directly and Git history is your recovery path.

**Q: Do multiple instances conflict?**
GUI and MCP share the same data folder and index database with built-in lock backoff, so normal concurrency is fine; for full isolation point `APISTUDIO_DB` at different index databases.

## Requests & debugging

**Q: A `{{variable}}` was not substituted?**
Check three things: the variable name spelling, whether it is defined in the current environment, and precedence (global < environment < runtime). The "Actual request" pane in the response area shows the real URL and headers after substitution — the fastest way to diagnose.

**Q: Are load-test results the same as server-side benchmarks?**
No. Load tests run from your machine and include script, assertion and client overhead, reflecting end-to-end performance from this machine — good for relative comparison and smoke checks, not a substitute for server-side benchmarking.

**Q: Requests after login keep returning 401?**
Check whether the token from the login response was written back to a variable by a post-response script, or rely on the cookie jar to replay cookies — but remember the jar lives in session memory only and is gone after an app restart, so log in again.

## AI & MCP

**Q: The Agent cannot reach the model?**
Verify the Base URL is complete (e.g. DeepSeek is `https://api.deepseek.com`), the API key is valid, and click "Test connection"; if the model dropdown is empty, click "Refresh models" first.

**Q: MCP tools return credentials as `******`?**
That is default masking, not a fault. Enable "Allow MCP to read plaintext credentials" under Settings → Credential protection when needed; execution and write tools never echo credentials under any circumstances.

**Q: Data in Cursor / Claude Code differs from the desktop app?**
It cannot — both share the same data folder where workspace files are the source of truth and SQLite is only the index. If it really diverges, check that the client config's `command` points to the same installation directory and that `APISTUDIO_DB` is not redirecting to another index database.

## Updates

**Q: Update download fails or reports a signature mismatch?**
Signature verification is enforced: a mismatched signature or incomplete download never becomes installable. Retry the download or install over the top manually from [Releases](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/releases); data inside the software folder survives an in-place install.

**Q: How do I disable auto-update?**
Settings can turn off auto-check and auto-download independently while keeping manual checks.

---

No answer here? Open an issue on [GitHub Issues](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/issues) with reproduction steps, OS version and logs.
