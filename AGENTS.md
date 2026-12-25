# AGENTS.md — SigmaOS-macchanger

## Build & Test

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

## Rules

- No unsafe code (`#![forbid(unsafe_code)]`).
- No hardcoded secrets — env vars or secret manager only.
- GPL-3.0-or-later. SigmaOS identity only; no upstream project references.
- Single `main` branch; feature branches only for work needing tests.
- Tests follow AAA pattern.
- Component manifest: `COMPONENT.toml`. Interconnect: `tools-sigmaos.sh`.
- NO DEMO & NO STUB — real working code only.

## Component notes

- MAC address inspection/spoofing for SigmaOS network interfaces
  (Kali/Qubes MAC-isolation inspiration).
- `src/lib.rs`: `MacAddr` (parse `:`/`-`/`.` separators, multicast &
  locally-administered flags), `random_mac_from`/`random_mac` (reads
  exactly 6 bytes — never slurp `/dev/urandom`), `MacChanger` engine
  over `--sysfs` root + `Runner`/`ProcOutput` delegation to
  `ip(8)`/`ethtool(8)`, `plan_spoof`/`spoof`/`permanent`,
  `InterfaceInfo`, `format_interface`.
- `src/main.rs`: `sigmaos-macchanger` CLI — `list`, `show <iface>`,
  `spoof <iface> [mac]`, `permanent <iface>`, `random`; `--dry-run`,
  `--json`, `--sysfs`, `--state-dir`, `--entropy`.
- Invariants: multicast/broadcast MACs refused; random MACs are
  locally-administered unicast; original MAC saved once to
  `<state-dir>/<iface>.mac` before first spoof and consumed by a
  successful `permanent`; `--dry-run` never writes state or spawns
  `ip`.

## Repository Skill

- Read `.agents/skills/sigmaos-macchanger-maintenance/SKILL.md` before changing code, tests, manifests, or documentation.
- Also load `~/.agents/skills/sigmaos-universal-component-maintenance/SKILL.md` (universal rules for all SigmaOS repos).
- Also load `~/.agents/skills/sigmaos-engineering-principles-extended/SKILL.md` (domain-specific rules).
- Also load `.agents/skills/sigmaos-debian-mint-parity/SKILL.md`, `.agents/skills/sigmaos-testing-and-verification/SKILL.md`, and `.agents/skills/sigmaos-docs-wiki-and-security/SKILL.md`.
