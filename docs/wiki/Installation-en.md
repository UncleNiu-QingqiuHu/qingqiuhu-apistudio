[中文](<Installation>) · [English](<Installation-en>)

# Installation & first launch

## Download and install

Download the package for your operating system from [GitHub Releases](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/releases) — an NSIS installer on Windows, plus macOS and Linux builds — then install and run it directly; no extra dependencies are required.

## Portability and the data folder

- **The data model, stated plainly**: workspace files (plain-text JSON) are the single source of truth, while SQLite (`qingqiuhu-apistudio.db`, WAL mode) serves only as a rebuildable local index; the default workspace lives in the `workspace/` subfolder of the data folder, and attached or cloned Git workspaces can sit at any path.
- The data folder lives in the **`Data` subfolder next to the executable** by default (the SQLite index, preference files, encrypted credentials, default workspace and `logs/` runtime logs all together); when the program directory is not writable it falls back to the `Data` subfolder of the system user-data directory, and the About page shows which mode is active.
- **Backup scope**: if you only use the default workspace, copying the whole software folder carries everything; once a Git workspace is attached or cloned to another path (e.g. `D:\repos\api`), that directory's request data must be backed up separately — copying only the software folder loses it.

## What happens on first launch

First launch (new database) creates a default project and pins a built-in "Quick tour" document plus an "Example requests" group at the top of the request tree:

- There are 6 example requests (list users, user detail, create / update / delete user, current session user) with 6 matching mock rules; the default environment ships `baseUrl=http://127.0.0.1:3658` and `token=demo-token`.
- Start the built-in mock server and you can send the example requests and pass their assertions **without internet access** — the fastest way to learn the app.
- Examples are seeded once only; deleting them does not regenerate on restart, and example requests can be removed to the trash like any other.

## UI language and theme

- Switch between Chinese and English from the top bar; every view, dialog and message is bilingual.
- Light / dark theme follows the system on first launch and can be changed any time.

## System tray and close behavior

Closing the window asks every time by default: minimize to tray / quit / cancel, with a "remember my choice" checkbox; after choosing minimize, closing always hides to the tray. Left-click restores the main window, the right-click menu offers "Show main window" and "Quit". The preference can be changed under Settings → Window & tray.

## Online updates

- The first check runs 8 seconds after launch, then every 6 hours.
- New versions download in the background by default and are verified with minisign; the download then waits in a "ready to install" state until you confirm, after which the app restarts.
- Auto-check / auto-download toggles, manual checks and download retry are supported; release notes and progress appear on the updater card.
- Signature verification is enforced: a mismatched signature or incomplete download never becomes installable.

## Windows code signing

The Windows executable, installer and uninstaller (`uninstall.exe`) are signed with the self-signed root CA "Qingqiuhu Digital Signature Root CA"; the root certificate `QingqiuhuCodeSignRootCA.cer` ships with every release. Deploy it to "Trusted Root Certification Authorities" via GPO so UAC and Explorer show a trusted publisher; otherwise the unknown-publisher warning is expected.
