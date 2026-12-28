//! The program for Linux, linked by Zig. It has the C library of every Linux
//! with it, so this works on Windows and for older systems.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::package::target_dir;
use crate::{Result, root};

const TRIPLE: &str = "x86_64-unknown-linux-gnu";
/// Debian 10, Ubuntu 20.04, Oracle Linux 8 and all that came later.
const GLIBC: &str = "2.28";

/// What the library for gamepads takes from libudev. Every Linux has that, but
/// it is not here to link with.
const UDEV: &[&str] = &[
    "udev_device_get_action",
    "udev_device_get_devnode",
    "udev_device_get_property_value",
    "udev_device_get_syspath",
    "udev_device_new_from_syspath",
    "udev_device_unref",
    "udev_enumerate_add_match_property",
    "udev_enumerate_add_match_subsystem",
    "udev_enumerate_get_list_entry",
    "udev_enumerate_new",
    "udev_enumerate_scan_devices",
    "udev_enumerate_unref",
    "udev_list_entry_get_name",
    "udev_list_entry_get_next",
    "udev_monitor_enable_receiving",
    "udev_monitor_filter_add_match_subsystem_devtype",
    "udev_monitor_get_fd",
    "udev_monitor_new_from_netlink",
    "udev_monitor_receive_device",
    "udev_monitor_unref",
    "udev_new",
    "udev_unref",
];

pub fn is_here() -> bool {
    let mut command = Command::new("cargo-zigbuild");
    command.arg("--version").stdout(Stdio::null()).stderr(Stdio::null());
    command.status().is_ok_and(|s| s.success())
}

pub fn build() -> Result<PathBuf> {
    if !is_here() {
        return Err("cargo-zigbuild is missing: cargo install --locked cargo-zigbuild, and Zig: https://ziglang.org".into());
    }
    let out = target_dir();
    // A library with the names alone.
    let udev = out.join("udev");
    fs::create_dir_all(&udev)?;
    let source = udev.join("udev.c");
    fs::write(&source, UDEV.iter().map(|f| format!("void {f}(void) {{}}\n")).collect::<String>())?;
    let mut cc = Command::new("cargo-zigbuild");
    cc.args(["zig", "cc", "--", "-target", &format!("x86_64-linux-gnu.{GLIBC}"), "-shared"]);
    cc.args(["-Wl,-soname,libudev.so.1", "-o"]).arg(udev.join("libudev.so")).arg(&source);
    run(cc)?;

    // This takes the place of the script that looks for the real one.
    let config = udev.join("config.toml");
    // A literal string of TOML, as the path may have a `\`.
    let text = format!(
        "[target.{TRIPLE}.libudev]\nrustc-link-lib = [\"udev\"]\nrustc-link-search = ['{}']\n",
        udev.display()
    );
    fs::write(&config, text)?;
    let mut cargo = Command::new("cargo-zigbuild");
    cargo.current_dir(root()).args(["zigbuild", "--release", "--package", "flairx-app"]);
    cargo.args(["--target", &format!("{TRIPLE}.{GLIBC}"), "--config"]).arg(&config);
    run(cargo)?;
    Ok(out.join(TRIPLE).join("release/FlairX-Mod-Manager"))
}

fn run(mut command: Command) -> Result<()> {
    if command.status()?.success() { Ok(()) } else { Err("the build for Linux failed".into()) }
}
