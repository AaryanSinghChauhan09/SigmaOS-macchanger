//! sigmaos-macchanger — MAC address inspection and spoofing.
//!
//! `list` / `show` / `spoof` / `permanent` / `random` over sysfs +
//! `ip(8)`/`ethtool(8)`. `--dry-run` prints the argv plan without
//! executing; `--json` emits machine-readable output.

use sigmaos_macchanger_lib::{format_interface, CommandRunner, MacAddr, MacChanger, MacError};
use std::path::PathBuf;
use std::process::ExitCode;

const PROG: &str = "sigmaos-macchanger";
const VERSION: &str = "0.1.0";

fn usage() -> &'static str {
    "Usage: sigmaos-macchanger [<option>…] <command> [args…]\n\
     \n\
     Commands:\n\
     \x20 list                     list interfaces and MAC addresses\n\
     \x20 show <iface>             show one interface\n\
     \x20 spoof <iface> [mac]      set a random (or given) MAC address\n\
     \x20 permanent <iface>        restore the factory/permanent MAC\n\
     \x20 random                   print a random locally-administered MAC\n\
     \n\
     Options:\n\
     \x20     --dry-run            print the ip(8) plan; change nothing\n\
     \x20     --json               machine-readable output\n\
     \x20     --sysfs <path>       sysfs root (default /sys)\n\
     \x20     --state-dir <path>   saved-MAC state dir\n\
     \x20                           (default /var/lib/sigmaos/macchanger)\n\
     \x20     --entropy <path>     entropy source (default /dev/urandom)\n\
     \x20     --help                show this help\n\
     \x20     --version             show the version\n"
}

fn usage_error(msg: &str) -> i32 {
    eprintln!("{PROG}: error: {msg}");
    eprintln!();
    eprint!("{}", usage());
    2
}

struct Cli {
    command: String,
    positional: Vec<String>,
    dry_run: bool,
    json: bool,
    sysfs: PathBuf,
    state_dir: PathBuf,
    entropy: PathBuf,
}

fn default_state_dir() -> PathBuf {
    PathBuf::from("/var/lib/sigmaos/macchanger")
}

fn parse_args() -> Result<Cli, i32> {
    let mut cli = Cli {
        command: String::new(),
        positional: Vec::new(),
        dry_run: false,
        json: false,
        sysfs: PathBuf::from("/sys"),
        state_dir: default_state_dir(),
        entropy: PathBuf::from("/dev/urandom"),
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                print!("{}", usage());
                return Err(0);
            }
            "--version" => {
                println!("{PROG} (SigmaOS) {VERSION}");
                return Err(0);
            }
            "--dry-run" => cli.dry_run = true,
            "--json" => cli.json = true,
            "--sysfs" => {
                i += 1;
                cli.sysfs = PathBuf::from(take(&args, i, "--sysfs")?);
            }
            "--state-dir" => {
                i += 1;
                cli.state_dir = PathBuf::from(take(&args, i, "--state-dir")?);
            }
            "--entropy" => {
                i += 1;
                cli.entropy = PathBuf::from(take(&args, i, "--entropy")?);
            }
            other if other.starts_with('-') => {
                return Err(usage_error(&format!("unknown option {other}")));
            }
            other => {
                if cli.command.is_empty() {
                    cli.command = other.to_string();
                } else {
                    cli.positional.push(other.to_string());
                }
            }
        }
        i += 1;
    }
    if cli.command.is_empty() {
        return Err(usage_error("missing command"));
    }
    Ok(cli)
}

fn take(args: &[String], i: usize, opt: &str) -> Result<String, i32> {
    args.get(i)
        .cloned()
        .ok_or_else(|| usage_error(&format!("{opt} takes a path")))
}

fn json_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn iface_json(
    name: &str,
    mac: Option<MacAddr>,
    operstate: Option<&str>,
    carrier: Option<bool>,
) -> String {
    let mac_s = mac
        .map(|m| format!("\"{}\"", m))
        .unwrap_or_else(|| "null".into());
    let state = operstate
        .map(|s| format!("\"{}\"", json_escape(s)))
        .unwrap_or_else(|| "null".into());
    let car = match carrier {
        Some(true) => "true",
        Some(false) => "false",
        None => "null",
    };
    format!(
        "{{\"name\":\"{}\",\"mac\":{},\"operstate\":{},\"carrier\":{}}}",
        json_escape(name),
        mac_s,
        state,
        car
    )
}

fn plan_json(plan: &[Vec<String>]) -> String {
    let steps: Vec<String> = plan
        .iter()
        .map(|argv| {
            let inner: Vec<String> = argv
                .iter()
                .map(|a| format!("\"{}\"", json_escape(a)))
                .collect();
            format!("[{}]", inner.join(","))
        })
        .collect();
    format!("{{\"plan\":[{}]}}", steps.join(","))
}

fn run(cli: Cli) -> Result<(), MacError> {
    let mc = MacChanger::new(
        cli.sysfs.clone(),
        cli.state_dir.clone(),
        cli.entropy.clone(),
        CommandRunner,
    );
    match cli.command.as_str() {
        "list" => {
            let ifs = mc.interfaces()?;
            if cli.json {
                let items: Vec<String> = ifs
                    .iter()
                    .map(|i| iface_json(&i.name, i.mac, i.operstate.as_deref(), i.carrier))
                    .collect();
                println!("[{}]", items.join(","));
            } else {
                for i in &ifs {
                    println!("{}", format_interface(i));
                }
            }
        }
        "show" => {
            let name = cli.positional.first().ok_or_else(|| {
                eprintln!("{PROG}: error: show takes an interface name");
                MacError::NoInterface(String::new())
            })?;
            let info = mc.interface_info(name)?;
            if cli.json {
                println!(
                    "{}",
                    iface_json(
                        &info.name,
                        info.mac,
                        info.operstate.as_deref(),
                        info.carrier
                    )
                );
            } else {
                println!("{}", format_interface(&info));
            }
        }
        "spoof" => {
            let name = cli.positional.first().ok_or_else(|| {
                eprintln!("{PROG}: error: spoof takes an interface name");
                MacError::NoInterface(String::new())
            })?;
            let mac = match cli.positional.get(1) {
                Some(text) => MacAddr::parse(text)?,
                None => mc.new_random_mac()?,
            };
            let plan = mc.spoof(name, Some(mac), cli.dry_run)?;
            if cli.json {
                println!("{}", plan_json(&plan));
            } else if cli.dry_run {
                for step in &plan {
                    println!("ip {}", step.join(" "));
                }
            } else {
                println!("{name}: MAC set to {mac}");
            }
        }
        "permanent" => {
            let name = cli.positional.first().ok_or_else(|| {
                eprintln!("{PROG}: error: permanent takes an interface name");
                MacError::NoInterface(String::new())
            })?;
            let plan = mc.permanent(name, cli.dry_run)?;
            if cli.json {
                println!("{}", plan_json(&plan));
            } else if cli.dry_run {
                for step in &plan {
                    println!("ip {}", step.join(" "));
                }
            } else {
                println!("{name}: permanent MAC restored");
            }
        }
        "random" => {
            let mac = mc.new_random_mac()?;
            println!("{mac}");
        }
        other => {
            eprintln!("{PROG}: error: unknown command {other:?}");
            return Err(MacError::NoInterface(other.to_string()));
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let cli = match parse_args() {
        Ok(c) => c,
        Err(code) => return ExitCode::from(code as u8),
    };
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{PROG}: error: {e}");
            ExitCode::from(1)
        }
    }
}
