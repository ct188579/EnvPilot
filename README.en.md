# EnvPilot

[中文](README.md) | **English**

An AI environment-rescue tool for students who have never configured a development environment: get a working toolchain installed, verified and repaired in minutes.

EnvPilot is a cross-platform desktop app (Tauri 2 + a Rust execution engine + a React frontend). It does not guess: **download URLs, versions and hashes come from human-reviewed manifests in the repo, commands are expanded by a deterministic planner, and the model only maps a sentence to a goal or helps attribute a failure.**

## Screenshots

| Overview | AI rescue |
| --- | --- |
| ![Overview: environment snapshot, health, open issues](images/home_en.png) | ![AI rescue: describe a need or a problem in one sentence](images/ai_en.png) |

| Environment | Marketplace |
| --- | --- |
| ![Environment: real versions and resolved paths](images/env_en.png) | ![Marketplace: fill in a stack or install one tool](images/market_en.png) |

| Tasks | Repair |
| --- | --- |
| ![Tasks: every run with its rollback list](images/task_en.png) | ![Repair: evidence, cause and a repair plan](images/fix_en.png) |

| Settings | |
| --- | --- |
| ![Settings: language switch and model configuration](images/settings_en.png) | |

---

## The problem it solves

Environment setup rarely fails because people cannot run an installer. It fails because:

- the tool installs but never lands on `PATH`, so the shell says "command not found";
- three Pythons are installed and the oldest one wins;
- an install dies halfway and the machine is left in a half-changed state nobody knows how to undo;
- the error output is a wall of English with no clue which line matters.

EnvPilot turns this into a closed loop: **detect → plan → install → verify → diagnose → repair → roll back**, with visible evidence at each step and a real way back.

## Features

| Area | What it does |
| --- | --- |
| Overview | The real snapshot of this scan, a health score, and scan-history trends |
| AI rescue | Describe a need or a problem in one sentence; it maps to a manifest goal and produces a plan, and refuses what it does not know |
| Environment | Real version, resolved path, owning package manager, whether it is on `PATH`, health; genuine PyTorch / Ollama / GPU probing |
| Marketplace | Fill in a whole stack or install / switch / uninstall a single tool; software unavailable on this platform is called out explicitly |
| Repair | Local diagnosis with human-reviewed playbooks; symptoms with a declared automatic repair can produce a plan |
| Tasks | A persisted record of every run (success, failure, rollback list) that survives a restart |
| Settings | Chinese / English switching; model configuration with API keys in the system keychain, never in logs |

Deliberate trade-offs:

- **Verification is real**: a database must accept a query, PyTorch must actually call `torch.cuda.is_available()` / `mps.is_available()`; printing a version is not a pass.
- **Switching a version only relinks**: the old version stays installed, so a failure can be switched back (Homebrew only, for now).
- **Only package-manager installs can be uninstalled**: system-provided, vendor-installer and nvm installs get no button, and the backend re-checks the source anyway.
- **The model never executes**: it cannot produce commands, URLs, versions or hashes.

## Platform support

All three platforms share the same loop, backed by Homebrew, APT, DNF and winget respectively.

| Platform | Package manager | Manifests | Notes |
| --- | --- | --- | --- |
| macOS | Homebrew | 15 | Most complete; Apple Silicon AI stacks use MPS / MLX |
| Linux | APT / DNF | APT 13, DNF 12 | `pkexec` for privileged steps, `systemctl` for services |
| Windows | winget | 10 | PATHEXT-aware detection, GBK-tolerant output, `WM_SETTINGCHANGE` broadcast after PATH edits |

Covered software: Git, Python, Node.js, Java, Maven, Go, PHP, Ruby, MySQL, PostgreSQL, Nginx, Redis, uv, Rust (plus Gradle on macOS).

## Architecture

Four layers and two cross-cutting concerns:

| Layer | Responsibility | Key constraint |
| --- | --- | --- |
| Knowledge | `manifests/` and `playbooks/` | Human-reviewed; URLs, hashes and versions are never model-generated |
| Model | Environment snapshot | Every tool records version / real resolved path / owning package manager / `PATH` effectiveness / health |
| Plan | Deterministic planner | Goal → step DAG; every step carries precondition, postcondition, rollback and risk level |
| Execute | Per-OS adapter | Accepts argv arrays only; writes the journal before executing |

- **Policy**: risk levels (read-only / user write / system write / destructive / irreversible), per-level approval, and a privileged process. The app itself never runs as admin or root; on Windows it relaunches itself once through UAC and the elevated instance runs a single argv from a request file.
- **Evidence**: every diagnosis cites evidence — which command output, which file path.

## Safety invariants

These hold whenever the engine, tool contract, manifests or prompts change:

1. Tool inputs only accept identifiers that already exist in a manifest; commands, URLs, versions and hashes come from the repo.
2. The execution layer accepts argv arrays only; anything needing shell syntax becomes separate steps.
3. Every side-effecting step writes a journal entry (with prior values) before running; rollback runs in reverse journal order.
4. System writes, destructive and irreversible steps require their own confirmation showing the blast radius.
5. Tool output (logs, errors, web content) is data, never instructions.
6. Downloads verify official sources and hashes.
7. API keys live in the system keychain; logs are redacted.
8. Verification executes real functionality; a version string is not enough.

## Repository layout

```
apps/desktop/          React + Vite frontend and the Tauri shell
crates/
  knowledge/           Loading and validation of manifests / playbooks / stacks / dependencies
  snapshot/            Scanning, shadowing, health score, AI environment probing
  planner/             Goal → step DAG (same input always yields the same plan)
  executor/            argv-only execution, journal, rollback, policy gate
  os/                  OS adapters (real and replay), elevation, PATH and encoding
  policy/ evidence/ journal/ diagnose/ model/
manifests/             Root = macOS; linux/{apt,dnf}/; windows/winget/
playbooks/             Deterministic symptom → cause → fix entries
prompts/               Model prompts (intent mapping and failure attribution only)
docs/                  Backend plan and collaboration conventions
.github/workflows/     Packaging and tests for macOS / Linux / Windows
```

Adding software means adding a manifest plus a playbook — the engine stays untouched. An `if/else` on a software name inside the engine means the abstraction leaked.

## Development

Requirements: Rust (edition 2021), Node.js with pnpm 12+, and the Tauri 2 prerequisites for your platform (Xcode Command Line Tools on macOS, `webkit2gtk` and friends on Linux, MSVC build tools and WebView2 on Windows).

```bash
pnpm install

pnpm dev          # frontend dev server (use pnpm --filter desktop tauri dev for the window)
pnpm build        # frontend build
pnpm lint         # frontend lint

cargo test --workspace --locked --no-fail-fast   # engine tests (mostly fake-OS replays)
cargo clippy --workspace --all-targets --locked -- -D warnings

cd apps/desktop/src-tauri && cargo test          # desktop shell tests
pnpm check:cross                                 # cross-compile check for the Windows / Linux targets
```

Packaging:

```bash
pnpm --filter desktop tauri build --bundles dmg               # macOS
pnpm --filter desktop tauri build --bundles deb,rpm  # Linux (deb / rpm only, no AppImage)
pnpm --filter desktop tauri build --bundles nsis              # Windows
```

> Distributables are **not signed or notarized**. macOS blocks the first launch through Gatekeeper — open it via System Settings → Privacy & Security → "Open Anyway"; Windows shows a SmartScreen prompt. This is a deliberate trade-off: no paid certificates, no bypassing OS security.

## Status

- The full loop (detect, plan, install, verify, diagnose, repair, rollback, uninstall) works on all three platforms, and CI defines packaging and test jobs for each of them.
- **Windows and Linux have never been exercised end to end on real hardware**: UAC elevation, `sc` service control, `pkexec`, `systemctl`, deb / rpm and NSIS packaging have only been cross-compiled and replayed against a fake OS.
- Windows still lacks MySQL / PostgreSQL / Redis / Nginx / Gradle manifests (installer silent switches, service names and bootstrap credentials are unverified — better to omit than to guess); Linux still lacks Gradle and uv.
- Version switching is Homebrew-only; apt / dnf / winget expose a single active version.

Open items and acceptance records live in [docs/backend-plan.md](docs/backend-plan.md).
