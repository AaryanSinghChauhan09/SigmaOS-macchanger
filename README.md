# SigmaOS-macchanger

MAC address inspection and spoofing for SigmaOS network interfaces —
random locally-administered addresses, permanent (factory) restore,
dry-run planning, and JSON output. Inspired by Kali/Qubes MAC
isolation patterns for privacy and network compartmentalization.

## CLI

```sh
sigmaos-macchanger list                  # interfaces + MACs + operstate
sigmaos-macchanger show eth0             # one interface
sigmaos-macchanger spoof eth0            # random local-admin MAC
sigmaos-macchanger spoof eth0 02:aa:bb:cc:dd:ee   # specific MAC
sigmaos-macchanger permanent eth0        # restore factory MAC
sigmaos-macchanger random                # print a random MAC
```

Options: `--dry-run` (print the `ip(8)` plan, change nothing),
`--json`, `--sysfs <path>`, `--state-dir <path>`, `--entropy <path>`.

## Behavior

- Interfaces are enumerated from sysfs (`/sys/class/net`); link
  changes delegate to `ip link set dev <if> down|address|up` and the
  permanent fallback to `ethtool -P`.
- The first spoof saves the current MAC to
  `/var/lib/sigmaos/macchanger/<if>.mac`; `permanent` restores the
  saved address (or the ethtool permanent address) and consumes the
  saved file.
- Multicast/broadcast addresses are refused; random addresses are
  always locally-administered unicast (`02:`/`06:`/`0a:`/`0e:` family).
- Requires `CAP_NET_ADMIN` for actual changes; `--dry-run` needs none.

## Development

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

See `AGENTS.md` and `.agents/skills/sigmaos-macchanger-maintenance/SKILL.md`.

## See Also

- [SigmaOS](https://github.com/AaryanSinghChauhan09/SigmaOS) — fleet connector & registry
- [SigmaOS-meta](https://github.com/AaryanSinghChauhan09/SigmaOS-meta) — fleet status & agent guide
- [SigmaOS-ISO](https://github.com/AaryanSinghChauhan09/SigmaOS-ISO) — bootable images + installers
