# Grab

A fast download manager for Windows, with a Chrome extension.

Status: an empty window. Downloading is not built yet.

## What you will need

- Windows 10 or 11
- Node.js 26 and npm
- rustup, which installs Rust: `winget install Rustlang.Rustup`
- Rust, stable, GNU version: `rustup default stable-x86_64-pc-windows-gnu`
- MinGW: `winget install BrechtSanders.WinLibs.POSIX.MSVCRT`

Open a new terminal after installing them. Visual Studio is not needed.

Keep the project in a folder whose path has no spaces: MinGW cannot link it otherwise.

## Commands

| Command | What it does |
|---|---|
| `npm ci` | Installs the packages |
| `npm run tauri dev` | Opens the app and reloads it as you edit |
| `npm run tauri build` | Builds `src-tauri/target/release/grab.exe` |
| `npm run verify` | Runs every check: types, lint, format, tests and the front-end build |

## Read more

- `AGENTS.md`: the rules for everyone, human or agent, changing this repo.
- `PROJECT_BRIEF.md`: the product and the reasons behind it.
- `docs/`: architecture, plans, decisions and status. Not in this repo.

## License

[fill: private, open source or commercial]
