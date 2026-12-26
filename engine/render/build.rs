//! Embeds build version/commit metadata (`REDEMPTION_RELEASE_VERSION`, `REDEMPTION_GIT_REV`)
//! and the Sacred Heart Windows application icon (`assets/redemption.ico`) into `redemption.exe`
//! on Windows MSVC targets using the Windows SDK resource compiler (`rc.exe`).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/redemption.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../VERSION");
    println!("cargo:rerun-if-env-changed=REDEMPTION_RELEASE_VERSION");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let repo_root = manifest_dir.parent().and_then(Path::parent).unwrap_or(&manifest_dir);

    let release_version = env::var("REDEMPTION_RELEASE_VERSION")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            fs::read_to_string(repo_root.join("VERSION"))
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".to_string()));
    println!("cargo:rustc-env=REDEMPTION_RELEASE_VERSION={release_version}");

    let git_rev = Command::new("git")
        .args(["-C", &repo_root.to_string_lossy(), "rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    println!("cargo:rustc-env=REDEMPTION_GIT_REV={git_rev}");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }

    let ico = manifest_dir.join("assets").join("redemption.ico");
    if !ico.exists() {
        println!("cargo:warning=icon file {} not found; skipping exe icon embedding", ico.display());
        return;
    }

    let Some(rc_exe) = find_rc_exe() else {
        println!("cargo:warning=rc.exe not found; skipping Windows exe icon embedding");
        return;
    };

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let rc_file = out_dir.join("redemption.rc");
    let res_file = out_dir.join("redemption.res");

    // Forward slashes work cleanly in rc.exe string literals without backslash escaping issues.
    let ico_rc_path = ico.to_string_lossy().replace('\\', "/");
    let rc_contents = format!("1 ICON \"{ico_rc_path}\"\n");
    if let Err(e) = fs::write(&rc_file, rc_contents) {
        println!("cargo:warning=failed to write {}: {e}", rc_file.display());
        return;
    }

    let status = Command::new(&rc_exe)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_file)
        .arg(&rc_file)
        .status();

    match status {
        Ok(s) if s.success() && res_file.exists() => {
            println!("cargo:rustc-link-arg-bin=redemption={}", res_file.display());
        }
        Ok(s) => {
            println!("cargo:warning=rc.exe ({}) exited with {s}; skipping exe icon", rc_exe.display());
        }
        Err(e) => {
            println!("cargo:warning=failed to run rc.exe ({}): {e}; skipping exe icon", rc_exe.display());
        }
    }
}

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(path_var) = env::var("PATH") {
        for dir in env::split_paths(&path_var) {
            let cand = dir.join("rc.exe");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }

    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86") => "x86",
        Ok("aarch64") => "arm64",
        _ => "x64",
    };

    for root in [
        r"C:\Program Files (x86)\Windows Kits\10\bin",
        r"C:\Program Files\Windows Kits\10\bin",
        r"C:\Program Files (x86)\Windows Kits\8.1\bin",
    ] {
        let root_path = Path::new(root);
        let Ok(entries) = fs::read_dir(root_path) else { continue };
        let mut versions: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        // Prefer newest Windows SDK version.
        versions.sort();
        versions.reverse();
        for ver in versions {
            let cand = ver.join(arch).join("rc.exe");
            if cand.is_file() {
                return Some(cand);
            }
        }
        let direct = root_path.join(arch).join("rc.exe");
        if direct.is_file() {
            return Some(direct);
        }
    }
    None
}
