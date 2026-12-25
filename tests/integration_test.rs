//! Integration tests for sigmaos-macchanger (CLI level).

use std::path::PathBuf;
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_sigmaos-macchanger"))
}

/// Build a fixture sysfs root with `eth0`.
fn fixture() -> (PathBuf, PathBuf) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let root = std::env::temp_dir().join(format!("macchg-it-{}-{}", std::process::id(), n));
    let dir = root.join("sysfs/class/net/eth0");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("address"), "52:54:00:12:34:56\n").unwrap();
    std::fs::write(dir.join("operstate"), "up\n").unwrap();
    std::fs::write(dir.join("carrier"), "1\n").unwrap();
    let state = root.join("state");
    std::fs::create_dir_all(&state).unwrap();
    (root.join("sysfs"), state)
}

#[test]
fn help_version_random_list_show() {
    // Arrange / Act / Assert
    assert!(bin().arg("--help").output().unwrap().status.success());
    assert!(bin().arg("--version").output().unwrap().status.success());

    let (sysfs, state) = fixture();
    let out = bin()
        .args([
            "--sysfs",
            sysfs.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "list",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("eth0") && text.contains("52:54:00:12:34:56"));

    let out = bin()
        .args([
            "--sysfs",
            sysfs.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "show",
            "eth0",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());

    let out = bin().arg("random").output().unwrap();
    assert!(out.status.success());
    let mac = String::from_utf8_lossy(&out.stdout).trim().to_string();
    // locally-administered (bit1 set) + unicast (bit0 clear) → (octet & 3) == 2
    let first = u8::from_str_radix(&mac[..2], 16).unwrap();
    assert_eq!(first & 0x03, 0x02, "bad random MAC prefix: {mac}");
}

#[test]
fn dry_run_spoof_prints_plan_and_changes_nothing() {
    // Arrange
    let (sysfs, state) = fixture();
    // Act
    let out = bin()
        .args([
            "--sysfs",
            sysfs.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "--dry-run",
            "spoof",
            "eth0",
            "02:aa:bb:cc:dd:ee",
        ])
        .output()
        .unwrap();
    // Assert
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("ip link set dev eth0 down"));
    assert!(text.contains("address 02:aa:bb:cc:dd:ee"));
    assert!(text.contains("ip link set dev eth0 up"));
    // sysfs untouched
    let cur = std::fs::read_to_string(sysfs.join("class/net/eth0/address")).unwrap();
    assert_eq!(cur.trim(), "52:54:00:12:34:56");
    // state dir untouched
    assert!(!state.join("eth0.mac").exists());
}

#[test]
fn json_list_is_machine_readable() {
    // Arrange
    let (sysfs, state) = fixture();
    // Act
    let out = bin()
        .args([
            "--sysfs",
            sysfs.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "--json",
            "list",
        ])
        .output()
        .unwrap();
    // Assert
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("\"name\":\"eth0\""));
    assert!(text.contains("\"mac\":\"52:54:00:12:34:56\""));
    assert!(text.contains("\"carrier\":true"));
}

#[test]
fn spoof_rejects_multicast_and_missing_iface() {
    // Arrange
    let (sysfs, state) = fixture();
    // Act / Assert
    let out = bin()
        .args([
            "--sysfs",
            sysfs.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "--dry-run",
            "spoof",
            "eth0",
            "01:00:5e:00:00:01",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("multicast"));

    let out = bin()
        .args([
            "--sysfs",
            sysfs.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "show",
            "nope0",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("nope0"));
}
