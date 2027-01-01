[中文](<Data-and-Credentials>) · [English](<Data-and-Credentials-en>)

# Data & credential security

## Where data lives

- **The data model**: workspace files (plain-text JSON) are the single source of truth, while SQLite serves only as a rebuildable local index; the default workspace lives in the `workspace/` subfolder of the data folder, and attached or cloned Git workspaces can sit at any path.
- The data folder is the **`Data` subfolder next to the executable** by default: the index database `qingqiuhu-apistudio.db` (SQLite, WAL mode), `local-secrets/` ciphertexts, `keystore/` master-key carrier, `exports/`, the `update.json` / `window.json` preferences, the default workspace under `workspace/` and daily runtime logs under `logs/` all live inside it; if an older build kept files directly in the executable folder or the user data folder, they are copied into `Data` on first launch while the originals are kept.
- When the program folder is not writable, data falls back to the `Data` subfolder of the system user-data directory; the About page shows the current mode.
- The `APISTUDIO_DB` environment variable can point the index database elsewhere (multi-instance or testing).
- Multi-statement writes are wrapped in transactions that roll back entirely on failure; cross-process concurrency between GUI and MCP uses lock backoff.

## What is encrypted

**Encrypted**:

- The five auth-config fields on requests, folders and projects (Bearer token, Basic username / password, API key, OAuth2 token)
- Environment values flagged as secret
- The Xiaoqing Assistant model API key

**Not encrypted (plaintext)**: non-secret environment values, keys and values in Headers / Query / Cookies / Body (even if key names look like tokens), global variables, mock rules, unmasked normal parameters in history URLs, scripts and descriptions. Keep sensitive data out of these places.

## Encryption details

- Credential ciphertext has a **single copy**: `local-secrets/<workspace id>/<entity uid>.secret` in the data folder; SQLite index columns and workspace files only hold stripped definitions, rehydrated by decryption on the Rust side at read time.
- The cipher is **XChaCha20-Poly1305** with a fresh nonce per write and AAD bound to "workspace uid + entity uid + field name" — ciphertext copied to another entity fails to decrypt and is never reused.
- One 32-byte random master key per data folder, kept in `<data folder>/keystore/`: Windows DPAPI, macOS Keychain, Linux 0600 file (downgrade shown in the UI).

## Moving devices (important)

**Copying the data folder to another machine, user or device cannot decrypt credentials** (the master key is protected by OS-level, per-user mechanisms and does not travel with the folder) — re-enter credentials instead. A missing or broken master key never regenerates silently; the app prompts "clear this workspace's credentials" and start over, never falling back to plaintext.

Settings → Credential protection shows the current master-key carrier, the "Allow MCP to read plaintext credentials" toggle (off by default), "Clear this workspace's credentials" and "Rebuild master key" (only when no encrypted credentials exist).

## Backup advice

- If you only use the default workspace, periodically backing up the whole software folder (including `workspace/`, the `.db` index and `local-secrets/`) restores everything on the same machine.
- If a Git workspace is attached or cloned to another path, that workspace directory itself is the source of truth — back it up separately from the software data folder; for collaborative scenarios rely on the Git remote as the off-site copy.
- For cross-device migration: copy the data but re-enter credentials — keep critical credentials synced in a password manager.
