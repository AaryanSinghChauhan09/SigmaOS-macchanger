---
name: sigmaos-macchanger-maintenance
description: Maintenance rules, current status, competitor gap analysis, and verification gates for SigmaOS-macchanger.
---

# SigmaOS-macchanger — Component Maintenance Skill

Use this skill whenever modifying `SigmaOS-macchanger` code, tests,
manifests, or documentation.

## 1. Component Identity

| Field | Value |
|-------|-------|
| **Name** | `SigmaOS-macchanger` |
| **Kebab** | `macchanger` |
| **Description** | MAC address inspection and spoofing for SigmaOS network interfaces — random locally-administered addresses, permanent restore, dry-run and JSON output |
| **Version** | 0.1.0 |
| **Kind** | component |
| **Category** | System |
| **Language** | rust |
| **License** | GPL-3.0-or-later |
| **Tier** | Tier 2 |
| **Provides** | macchanger, mac-spoofing, interface-mac |
| **Depends on** | none |

## 2. Current Status

- **Working State:** Implemented — `src/lib.rs` (`MacAddr` parse/
  validate, `random_mac_from`/`random_mac`, `MacChanger` engine over
  sysfs + `Runner`/`ProcOutput`, `plan_spoof`/`spoof`/`permanent`,
  `InterfaceInfo`, `format_interface`) + `src/main.rs` CLI (`list`,
  `show`, `spoof`, `permanent`, `random`; `--dry-run`, `--json`,
  `--sysfs`, `--state-dir`, `--entropy`).
- **Maturity:** Beta
- **Test Evidence:** 12 AAA lib tests (MAC parse/flags, random bit
  math, fixture-sysfs enumeration, dry-run no-state, spoof state
  save, multicast refusal, permanent restore + ethtool fallback,
  entropy read) + 4 CLI integration tests (help/version/random,
  dry-run plan purity, JSON output, error paths); fmt/clippy clean;
  e2e-verified with fake `ip`/`ethtool` on PATH (spoof → state save →
  ip argv sequence; permanent → saved-original restore + state
  consumption).
- **Next Milestone:** randomize-on-boot integration (networkd/
  NetworkManager dispatcher hook), per-network MAC profiles,
  IPv6 temporary-address/privacy-token parity, vendor-prefix
  (`macchanger -m`) and ending-byte (`-e`) modes.
- **CI Workflows:** see `.github/workflows/component-ci.yml`
- **Git State:** `main`; GitHub repo pending rate-limit cooldown at
  time of writing (committed locally).

## 3. Rules & Guidelines

### 3.1 Non-Negotiable Directives (all SigmaOS repos)

- **SigmaOS Identity Only:** no upstream distro names in shipped code/CLI/docs.
- **No Demo, No Stub:** real tested code only.
- **No Unsafe Code:** `#![forbid(unsafe_code)]` enforced.
- **GPL-3.0-or-later.**
- **Zero Hardcoded Secrets.**

### 3.2 Component-Specific Rules

- **Entropy safety:** random MACs read *exactly* 6 bytes from the
  entropy source via `read_exact` — never `fs::read` a character
  device (`/dev/urandom` has no EOF; slurping hangs forever).
- **Address validity:** multicast/broadcast MACs (first octet bit 0
  set) are refused at plan time; random generation always yields
  locally-administered unicast (`(octet & 0x03) == 0x02`).
- **State discipline:** the pre-spoof MAC is saved once to
  `<state-dir>/<iface>.mac` *before* the first `ip link set`; a
  successful `permanent` consumes (deletes) the saved file.
  `--dry-run` must not write state or spawn `ip`.
- **Test isolation:** all process execution goes through `Runner`;
  sysfs access is rooted at `--sysfs`. Tests use fixture trees and
  `FakeRunner` — never touch real interfaces in tests.
- **Delegation:** link changes go through `ip(8)` (`link set dev …
  down|address|up`); permanent fallback through `ethtool -P`. Do not
  add ioctl/netlink unsafe paths — keep the mechanism delegating.

### 3.3 Build & Test Commands

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo build
cargo test
```

### 3.4 Competitor Gap Analysis (Kali/Qubes MAC isolation row)

| Capability | macchanger-class | SigmaOS-macchanger |
|---|---|---|
| Interface enumeration | ifconfig/ip link | implemented (sysfs `/sys/class/net`) |
| Random local-admin MAC | `-r` random | implemented (`spoof` w/o MAC) |
| Specific MAC set | positional arg | implemented (`spoof IFACE MAC`) |
| Permanent restore | `-p` | implemented (`permanent`, saved-MAC + ethtool fallback) |
| Vendor prefix mode | `-m` | missing (next) |
| Randomize on boot | dispatcher hook | missing (next) |
| IPv6 privacy parity | temp addresses | missing (next) |

### 3.5 Security & Documentation Notes

- Changing a MAC requires `CAP_NET_ADMIN`; failures surface as
  `CmdFailed` with the delegated stderr — no privilege escalation is
  attempted.
- State dir default `/var/lib/sigmaos/macchanger`; `--state-dir`
  overrides for tests/containers.
- Loopback (`lo`) has no meaningful MAC; the tool does not special-case
  it — sysfs reports `00:00:00:00:00:00` and spoof attempts fail at
  `ip(8)` as they should.

## 4. Verification Checklist Before Commit

- [ ] `cargo fmt --all -- --check` clean
- [ ] `cargo clippy --all-targets --all-features -- -D warnings` clean
- [ ] `cargo test` green (AAA tests for every new path)
- [ ] `COMPONENT.toml` maturity/test_evidence updated
- [ ] `STATUS.md` / `AI-AGENT-STATUS.md` regenerated
- [ ] Commit on `main`, push `origin main` (once GitHub repo exists)
