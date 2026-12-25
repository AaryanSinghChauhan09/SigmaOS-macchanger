# SigmaOS-macchanger — Status, Connections & AI Agent Rules

> **Last Inspected:** 2026-12-25 · **License:** `GPL-3.0-or-later` · **Maturity:** `Beta`

## 1. Current Working Status

- **Description:** MAC address inspection and spoofing for SigmaOS network interfaces — random locally-administered addresses, permanent restore, dry-run and JSON output
- **Category / Domain:** `system` (Networking, IPC & Protocols)
- **Primary Language:** `Rust` · **Source Files:** 2 (909 non-empty LOC) · **Dedicated Test Files:** 1
- **Rust Safety Guard (`#![forbid(unsafe_code)]`):** Yes

## 2. Connections

- **Provides:** `macchanger`, `mac-spoofing`, `interface-mac`
- **Depends On:** None declared

## 3. AI Agent Rules & Competitor Parity

- Read `.agents/skills/sigmaos-macchanger-maintenance/SKILL.md` before making changes.
- **Comparable Open-Source OS Benchmarks:** NetworkManager, systemd-networkd, iproute2, OpenBSD pf, WireGuard, Redox scheme IPC, D-Bus.
- Follow SigmaOS engineering standards: no stubs, SigmaOS identity only, single `main` branch, zero hardcoded secrets, AAA + FIRST tests.
