//! SigmaOS-macchanger — MAC address inspection and spoofing.
//!
//! Reads interface state from sysfs (`/sys/class/net`), generates
//! random locally-administered unicast addresses, and applies changes
//! through `ip(8)`/`ethtool(8)` behind a [`Runner`] abstraction so the
//! whole engine is testable offline.
//!
//! Kali/Qubes inspiration: per-interface MAC randomization for
//! network isolation and privacy; permanent (factory) MAC restore.

#![forbid(unsafe_code)]

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Errors surfaced by the macchanger engine.
#[derive(Debug, thiserror::Error)]
pub enum MacError {
    /// I/O failure (sysfs, state dir).
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    /// Invalid MAC address text.
    #[error("invalid MAC address {0:?} (expected XX:XX:XX:XX:XX:XX)")]
    BadMac(String),
    /// Multicast/broadcast address refused.
    #[error("refusing multicast/broadcast MAC {0}")]
    Multicast(String),
    /// Unknown or missing interface.
    #[error("no such interface: {0}")]
    NoInterface(String),
    /// A delegated command (`ip`/`ethtool`) failed.
    #[error("{prog} {args} failed ({code}): {stderr}")]
    CmdFailed {
        /// Program name.
        prog: String,
        /// Joined args.
        args: String,
        /// Exit code.
        code: i32,
        /// stderr text.
        stderr: String,
    },
}

/// Result alias.
pub type MacResult<T> = Result<T, MacError>;

/// A parsed MAC address (six octets).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MacAddr(pub [u8; 6]);

impl MacAddr {
    /// Parse `XX:XX:XX:XX:XX:XX` (also accepts `-` and `.` separators,
    /// case-insensitive).
    pub fn parse(text: &str) -> MacResult<Self> {
        let sep_count = text
            .chars()
            .filter(|c| *c == ':' || *c == '-' || *c == '.')
            .count();
        if sep_count != 5 {
            return Err(MacError::BadMac(text.to_string()));
        }
        let mut octets = [0u8; 6];
        let mut idx = 0;
        for part in text.split([':', '-', '.']) {
            if idx >= 6 || part.len() != 2 {
                return Err(MacError::BadMac(text.to_string()));
            }
            octets[idx] =
                u8::from_str_radix(part, 16).map_err(|_| MacError::BadMac(text.to_string()))?;
            idx += 1;
        }
        if idx != 6 {
            return Err(MacError::BadMac(text.to_string()));
        }
        Ok(Self(octets))
    }

    /// Canonical `xx:xx:xx:xx:xx:xx` lowercase form.
    fn render(&self) -> String {
        self.0
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(":")
    }

    /// Whether the address is multicast/broadcast (first octet bit 0 set).
    pub fn is_multicast(&self) -> bool {
        self.0[0] & 0x01 != 0
    }

    /// Whether the address is locally administered (first octet bit 1 set).
    pub fn is_locally_administered(&self) -> bool {
        self.0[0] & 0x02 != 0
    }
}

impl std::fmt::Display for MacAddr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.render())
    }
}

/// Build a random locally-administered unicast MAC from six bytes
/// (typically read from `/dev/urandom`). Sets bit 1 (local) and clears
/// bit 0 (unicast) of the first octet — the standard `02:`/`06:`/`0a:`/`0e:`
/// prefix family.
pub fn random_mac_from(bytes: &[u8; 6]) -> MacAddr {
    let mut o = *bytes;
    o[0] = (o[0] & 0xFE) | 0x02;
    MacAddr(o)
}

/// Read six bytes from `path` (default `/dev/urandom`) and derive a
/// random MAC. Reads exactly 6 bytes — never slurps the whole file
/// (character devices like `/dev/urandom` have no EOF).
pub fn random_mac(source: &Path) -> MacResult<MacAddr> {
    use std::io::Read;
    let mut f = fs::File::open(source)?;
    let mut buf = [0u8; 6];
    f.read_exact(&mut buf).map_err(|e| {
        if e.kind() == io::ErrorKind::UnexpectedEof {
            MacError::Io(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "entropy source shorter than 6 bytes",
            ))
        } else {
            MacError::Io(e)
        }
    })?;
    Ok(random_mac_from(&buf))
}

/// One network interface as seen in sysfs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceInfo {
    /// Interface name (`eth0`, `wlan0`, …).
    pub name: String,
    /// Current MAC address, if readable.
    pub mac: Option<MacAddr>,
    /// `operstate` (`up`, `down`, `unknown`, …) if present.
    pub operstate: Option<String>,
    /// Whether the interface has a carrier.
    pub carrier: Option<bool>,
}

/// Captured result of a delegated process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcOutput {
    /// Exit code.
    pub code: i32,
    /// stdout bytes.
    pub stdout: Vec<u8>,
    /// stderr bytes.
    pub stderr: Vec<u8>,
}

impl ProcOutput {
    /// Exit code 0?
    pub fn success(&self) -> bool {
        self.code == 0
    }
}

/// Process executor — abstracted for offline tests.
pub trait Runner: Send + Sync {
    /// Run `prog args...`.
    fn run(&self, prog: &str, args: &[String]) -> io::Result<ProcOutput>;
}

/// Real runner using `std::process::Command`.
pub struct CommandRunner;

impl Runner for CommandRunner {
    fn run(&self, prog: &str, args: &[String]) -> io::Result<ProcOutput> {
        let out = Command::new(prog).args(args).output()?;
        Ok(ProcOutput {
            code: out.status.code().unwrap_or(-1),
            stdout: out.stdout,
            stderr: out.stderr,
        })
    }
}

/// The macchanger engine.
pub struct MacChanger<R: Runner> {
    /// sysfs root (default `/sys`; tests use fixture trees).
    pub sysfs_root: PathBuf,
    /// Directory holding saved original MACs.
    pub state_dir: PathBuf,
    /// Entropy source for random MACs.
    pub entropy: PathBuf,
    /// Delegated-command executor.
    pub runner: R,
}

impl<R: Runner> MacChanger<R> {
    /// Build an engine with explicit paths.
    pub fn new(sysfs_root: PathBuf, state_dir: PathBuf, entropy: PathBuf, runner: R) -> Self {
        Self {
            sysfs_root,
            state_dir,
            entropy,
            runner,
        }
    }

    /// Enumerate interfaces under `<sysfs>/class/net`.
    pub fn interfaces(&self) -> MacResult<Vec<InterfaceInfo>> {
        let net = self.sysfs_root.join("class/net");
        let mut names: Vec<String> = fs::read_dir(&net)?
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        names.sort();
        names.iter().map(|n| self.interface_info(n)).collect()
    }

    /// Read one interface's sysfs state.
    pub fn interface_info(&self, name: &str) -> MacResult<InterfaceInfo> {
        let dir = self.sysfs_root.join("class/net").join(name);
        if !dir.is_dir() {
            return Err(MacError::NoInterface(name.to_string()));
        }
        let mac = fs::read_to_string(dir.join("address"))
            .ok()
            .and_then(|s| MacAddr::parse(s.trim()).ok());
        let operstate = fs::read_to_string(dir.join("operstate"))
            .ok()
            .map(|s| s.trim().to_string());
        let carrier = fs::read_to_string(dir.join("carrier"))
            .ok()
            .map(|s| s.trim() == "1");
        Ok(InterfaceInfo {
            name: name.to_string(),
            mac,
            operstate,
            carrier,
        })
    }

    /// The saved original MAC for `name`, if any.
    pub fn saved_original(&self, name: &str) -> MacResult<Option<MacAddr>> {
        let path = self.state_path(name);
        match fs::read_to_string(&path) {
            Ok(s) => MacAddr::parse(s.trim()).map(Some).map_err(|_| {
                MacError::Io(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("corrupt saved MAC in {}", path.display()),
                ))
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Generate a fresh random MAC.
    pub fn new_random_mac(&self) -> MacResult<MacAddr> {
        random_mac(&self.entropy)
    }

    /// Plan the `ip`/`ethtool` argv for a spoof. Pure — no side effects.
    /// `restore` selects permanent-MAC restore instead of set-address.
    pub fn plan_spoof(&self, name: &str, mac: Option<MacAddr>) -> MacResult<Vec<Vec<String>>> {
        self.interface_info(name)?; // existence check
        let mut steps = vec![vec![
            "link".into(),
            "set".into(),
            "dev".into(),
            name.into(),
            "down".into(),
        ]];
        if let Some(m) = mac {
            if m.is_multicast() {
                return Err(MacError::Multicast(m.to_string()));
            }
            steps.push(vec![
                "link".into(),
                "set".into(),
                "dev".into(),
                name.into(),
                "address".into(),
                m.to_string(), // Display impl
            ]);
        } else {
            // permanent restore path handled by caller via ethtool;
            // plan only covers the `ip` steps.
        }
        steps.push(vec![
            "link".into(),
            "set".into(),
            "dev".into(),
            name.into(),
            "up".into(),
        ]);
        Ok(steps)
    }

    /// Apply a MAC change. `mac = None` restores the saved original
    /// (or the ethtool permanent address when no saved MAC exists).
    /// `dry_run` returns the argv plan without executing.
    pub fn spoof(
        &self,
        name: &str,
        mac: Option<MacAddr>,
        dry_run: bool,
    ) -> MacResult<Vec<Vec<String>>> {
        let plan = self.plan_spoof(name, mac)?;
        if dry_run {
            return Ok(plan);
        }
        // Persist the pre-change MAC once, before touching the link.
        if mac.is_some() {
            let current = self.interface_info(name)?.mac;
            if let Some(c) = current {
                if self.saved_original(name)?.is_none() {
                    fs::create_dir_all(&self.state_dir)?;
                    fs::write(self.state_path(name), format!("{c}\n"))?;
                }
            }
        }
        for argv in &plan {
            let out = self.runner.run("ip", argv)?;
            if !out.success() {
                return Err(cmd_err("ip", argv, &out));
            }
        }
        Ok(plan)
    }

    /// Restore the factory/permanent MAC: saved original first,
    /// `ethtool -P` fallback.
    pub fn permanent(&self, name: &str, dry_run: bool) -> MacResult<Vec<Vec<String>>> {
        self.interface_info(name)?;
        let target = match self.saved_original(name)? {
            Some(m) => Some(m),
            None => self.ethtool_permanent(name)?,
        };
        let plan = self.plan_spoof(name, target)?;
        if dry_run {
            return Ok(plan);
        }
        if let Some(m) = target {
            for argv in &plan {
                let out = self.runner.run("ip", argv)?;
                if !out.success() {
                    return Err(cmd_err("ip", argv, &out));
                }
            }
            // Original consumed — remove saved state.
            let _ = fs::remove_file(self.state_path(name));
            let _ = m;
        }
        Ok(plan)
    }

    /// `ethtool -P <if>` permanent MAC, when available.
    pub fn ethtool_permanent(&self, name: &str) -> MacResult<Option<MacAddr>> {
        let out = match self.runner.run("ethtool", &["-P".into(), name.into()]) {
            Ok(o) if o.success() => o,
            _ => return Ok(None),
        };
        let text = String::from_utf8_lossy(&out.stdout);
        // "Permanent address: 00:11:22:33:44:55"
        for line in text.lines() {
            if let Some((_, val)) = line.split_once(':') {
                if let Ok(m) = MacAddr::parse(val.trim()) {
                    return Ok(Some(m));
                }
            }
        }
        Ok(None)
    }

    fn state_path(&self, name: &str) -> PathBuf {
        self.state_dir.join(format!("{name}.mac"))
    }
}

fn cmd_err(prog: &str, argv: &[String], out: &ProcOutput) -> MacError {
    MacError::CmdFailed {
        prog: prog.to_string(),
        args: argv.join(" "),
        code: out.code,
        stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
    }
}

/// Render an [`InterfaceInfo`] as one line: `name  mac  operstate carrier`.
pub fn format_interface(info: &InterfaceInfo) -> String {
    let mac = info
        .mac
        .map(|m| m.to_string())
        .unwrap_or_else(|| "??:??:??:??:??:??".to_string());
    let state = info.operstate.clone().unwrap_or_else(|| "?".to_string());
    let carrier = match info.carrier {
        Some(true) => "carrier",
        Some(false) => "no-carrier",
        None => "?",
    };
    format!("{:<12} {} {:<10} {}", info.name, mac, state, carrier)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// Fake runner: records calls, replays canned results per program+args.
    struct FakeRunner {
        calls: Mutex<Vec<(String, Vec<String>)>>,
        /// argv-prefix → (code, stdout, stderr)
        canned: HashMap<String, ProcOutput>,
        default_code: i32,
    }

    impl FakeRunner {
        fn new() -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                canned: HashMap::new(),
                default_code: 0,
            }
        }
        fn with_ethtool(mac: &str) -> Self {
            let mut r = Self::new();
            r.canned.insert(
                "ethtool -P".to_string(),
                ProcOutput {
                    code: 0,
                    stdout: format!("Permanent address: {mac}\n").into_bytes(),
                    stderr: Vec::new(),
                },
            );
            r
        }
    }

    impl Runner for FakeRunner {
        fn run(&self, prog: &str, args: &[String]) -> io::Result<ProcOutput> {
            self.calls
                .lock()
                .unwrap()
                .push((prog.to_string(), args.to_vec()));
            // canned keys are "prog first-arg" (e.g. "ethtool -P").
            let key = format!("{prog} {}", args.first().map(|s| s.as_str()).unwrap_or(""));
            if let Some(out) = self.canned.get(&key) {
                return Ok(out.clone());
            }
            Ok(ProcOutput {
                code: self.default_code,
                stdout: Vec::new(),
                stderr: Vec::new(),
            })
        }
    }

    /// Build a fixture sysfs tree with one interface.
    fn fixture_sysfs(name: &str, mac: &str) -> PathBuf {
        static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!(
            "macchg-sysfs-{}-{}-{}",
            std::process::id(),
            mac.replace(':', ""),
            n
        ));
        let dir = root.join("class/net").join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("address"), format!("{mac}\n")).unwrap();
        fs::write(dir.join("operstate"), "up\n").unwrap();
        fs::write(dir.join("carrier"), "1\n").unwrap();
        root
    }

    fn tmp_state(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("macchg-state-{}-{}", std::process::id(), tag));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn mac_parse_valid_and_invalid() {
        // Arrange / Act / Assert
        assert_eq!(
            MacAddr::parse("00:11:22:33:44:55").unwrap(),
            MacAddr([0x00, 0x11, 0x22, 0x33, 0x44, 0x55])
        );
        assert_eq!(
            MacAddr::parse("AA-BB-CC-DD-EE-FF").unwrap().to_string(),
            "aa:bb:cc:dd:ee:ff"
        );
        assert!(MacAddr::parse("00:11:22:33:44").is_err());
        assert!(MacAddr::parse("00:11:22:33:44:55:66").is_err());
        assert!(MacAddr::parse("zz:11:22:33:44:55").is_err());
        assert!(MacAddr::parse("0011:2233:4455").is_err());
    }

    #[test]
    fn mac_flags() {
        // Arrange / Act / Assert
        let unicast = MacAddr::parse("00:11:22:33:44:55").unwrap();
        let local = MacAddr::parse("02:11:22:33:44:55").unwrap();
        let multi = MacAddr::parse("01:11:22:33:44:55").unwrap();
        assert!(!unicast.is_multicast() && !unicast.is_locally_administered());
        assert!(!local.is_multicast() && local.is_locally_administered());
        assert!(multi.is_multicast());
    }

    #[test]
    fn random_mac_sets_local_unicast_bits() {
        // Arrange
        let bytes = [0xFF, 0x01, 0x02, 0x03, 0x04, 0x05];
        // Act
        let mac = random_mac_from(&bytes);
        // Assert
        assert_eq!(mac.0[0], 0xFE); // 0xFF & 0xFE | 0x02 = 0xFE
        assert!(mac.is_locally_administered());
        assert!(!mac.is_multicast());
        assert_eq!(&mac.0[1..], &[0x01, 0x02, 0x03, 0x04, 0x05]);
    }

    #[test]
    fn interfaces_lists_and_reads() {
        // Arrange
        let root = std::env::temp_dir().join(format!("macchg-multi-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (n, m) in [
            ("eth0", "52:54:00:12:34:56"),
            ("wlan0", "00:11:22:33:44:55"),
        ] {
            let d = root.join("class/net").join(n);
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("address"), format!("{m}\n")).unwrap();
            fs::write(d.join("operstate"), "up\n").unwrap();
        }
        let mc = MacChanger::new(
            root,
            tmp_state("list"),
            PathBuf::from("/dev/urandom"),
            FakeRunner::new(),
        );
        // Act
        let ifs = mc.interfaces().unwrap();
        // Assert
        assert_eq!(ifs.len(), 2);
        assert_eq!(ifs[0].name, "eth0");
        assert_eq!(ifs[0].mac.unwrap().to_string(), "52:54:00:12:34:56");
        assert_eq!(ifs[1].name, "wlan0");
    }

    #[test]
    fn interface_info_missing_errors() {
        // Arrange
        let sysfs = fixture_sysfs("eth0", "52:54:00:12:34:56");
        let mc = MacChanger::new(
            sysfs,
            tmp_state("missing"),
            PathBuf::from("/dev/urandom"),
            FakeRunner::new(),
        );
        // Act / Assert
        assert!(matches!(
            mc.interface_info("nope0"),
            Err(MacError::NoInterface(_))
        ));
    }

    #[test]
    fn spoof_dry_run_plans_without_executing() {
        // Arrange
        let sysfs = fixture_sysfs("eth0", "52:54:00:12:34:56");
        let state = tmp_state("dry");
        let runner = FakeRunner::new();
        let mc = MacChanger::new(sysfs, state.clone(), PathBuf::from("/dev/urandom"), runner);
        let mac = MacAddr::parse("02:00:00:00:00:01").unwrap();
        // Act
        let plan = mc.spoof("eth0", Some(mac), true).unwrap();
        // Assert
        assert_eq!(plan.len(), 3);
        assert_eq!(plan[1][4], "address");
        assert_eq!(plan[1][5], "02:00:00:00:00:01");
        assert!(
            mc.saved_original("eth0").unwrap().is_none(),
            "dry-run must not persist state"
        );
    }

    #[test]
    fn spoof_executes_and_saves_original() {
        // Arrange
        let sysfs = fixture_sysfs("eth0", "52:54:00:12:34:56");
        let state = tmp_state("exec");
        let mc = MacChanger::new(
            sysfs,
            state,
            PathBuf::from("/dev/urandom"),
            FakeRunner::new(),
        );
        let mac = MacAddr::parse("02:00:00:00:00:02").unwrap();
        // Act
        mc.spoof("eth0", Some(mac), false).unwrap();
        // Assert
        assert_eq!(
            mc.saved_original("eth0").unwrap().unwrap().to_string(),
            "52:54:00:12:34:56"
        );
    }

    #[test]
    fn spoof_refuses_multicast() {
        // Arrange
        let sysfs = fixture_sysfs("eth0", "52:54:00:12:34:56");
        let mc = MacChanger::new(
            sysfs,
            tmp_state("mc"),
            PathBuf::from("/dev/urandom"),
            FakeRunner::new(),
        );
        // Act / Assert
        assert!(matches!(
            mc.spoof(
                "eth0",
                Some(MacAddr::parse("01:00:5e:00:00:01").unwrap()),
                true
            ),
            Err(MacError::Multicast(_))
        ));
    }

    #[test]
    fn permanent_restores_saved_original() {
        // Arrange
        let sysfs = fixture_sysfs("eth0", "02:00:00:00:00:09");
        let state = tmp_state("perm");
        let mc = MacChanger::new(
            sysfs,
            state,
            PathBuf::from("/dev/urandom"),
            FakeRunner::new(),
        );
        fs::create_dir_all(&mc.state_dir).unwrap();
        fs::write(mc.state_path("eth0"), "52:54:00:12:34:56\n").unwrap();
        // Act
        mc.permanent("eth0", false).unwrap();
        // Assert: saved file consumed
        assert!(mc.saved_original("eth0").unwrap().is_none());
    }

    #[test]
    fn permanent_falls_back_to_ethtool() {
        // Arrange
        let sysfs = fixture_sysfs("eth0", "02:00:00:00:00:09");
        let state = tmp_state("perm-ethtool");
        let runner = FakeRunner::with_ethtool("52:54:00:aa:bb:cc");
        let mc = MacChanger::new(sysfs, state, PathBuf::from("/dev/urandom"), runner);
        // Act
        let plan = mc.permanent("eth0", true).unwrap();
        // Assert: plan contains the permanent address
        assert!(plan
            .iter()
            .any(|step| step.iter().any(|a| a == "52:54:00:aa:bb:cc")));
    }

    #[test]
    fn new_random_mac_reads_entropy() {
        // Arrange
        let sysfs = fixture_sysfs("eth0", "52:54:00:12:34:56");
        let ent = tmp_state("ent");
        fs::write(ent.join("urandom"), [0x11u8; 16]).unwrap();
        let mc = MacChanger::new(
            sysfs,
            tmp_state("rand"),
            ent.join("urandom"),
            FakeRunner::new(),
        );
        // Act
        let mac = mc.new_random_mac().unwrap();
        // Assert
        assert!(mac.is_locally_administered());
        assert!(!mac.is_multicast());
        assert_eq!(&mac.0[1..], &[0x11; 5]);
    }

    #[test]
    fn format_interface_renders_fields() {
        // Arrange
        let info = InterfaceInfo {
            name: "eth0".into(),
            mac: Some(MacAddr::parse("52:54:00:12:34:56").unwrap()),
            operstate: Some("up".into()),
            carrier: Some(true),
        };
        // Act
        let line = format_interface(&info);
        // Assert
        assert!(line.contains("eth0"));
        assert!(line.contains("52:54:00:12:34:56"));
        assert!(line.contains("up"));
        assert!(line.contains("carrier"));
    }
}
