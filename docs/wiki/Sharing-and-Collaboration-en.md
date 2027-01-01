[中文](<Sharing-and-Collaboration>) · [English](<Sharing-and-Collaboration-en>)

# Sharing & collaboration

There are two ways to hand a project to teammates or external partners; pick by scenario.

## Share package: one-off hand-off

For one-time hand-offs to people **without repository access**:

1. Click "Generate share package" in the Share view: the project's folders, requests, mock rules, test cases and suites, flows and workspace environments are packed into one JSON file with an FNV-1a checksum.
2. **Credential safety**: auth fields and environment variables flagged secret are always empty in the package — no keys leak.
3. The recipient picks a target workspace and clicks "Import as new project": every entity gets a fresh uid with test-case and flow references remapped, existing projects are untouched and no Git commit is created.

## Git workspace collaboration: continuous team sync

For ongoing team synchronization, the Collaborate view creates, attaches or clones workspace directories:

- A workspace **is a Git repository**; projects land as JSON files in a mirrored tree and those files are the single source of truth, while SQLite serves only as a local index.
- A workspace without Git is non-collaborative: deleted requests go to the trash; clicking "Enable collaboration" (runs `git init`) flips it to collaborative, where deletion removes files directly and Git history handles rollback.
- Once enabled: status and diff views, commits with messages, fast-forward-only pulls (explicit "pull and merge" when diverged), push, **per-file conflict resolution**, history browsing with file restore and workspace verification.
- **Credentials never enter repository files**: they are stripped into a locally encrypted overlay (`.secret` ciphertext) under the application data directory; commits also scan the staging area for credentials and verify dangling references first.

## Which one

| Scenario | Share package | Git collab |
|---|---|---|
| External partner, one-off delivery | ✅ | — |
| Team maintaining together long-term | — | ✅ |
| Full change history and rollback needed | — | ✅ |
| Recipient must not touch the repo | ✅ | — |

Always review the preview and checksum before importing or merging; accidentally deleted requests can be restored from the trash (collaborative workspaces rely on Git history instead).
