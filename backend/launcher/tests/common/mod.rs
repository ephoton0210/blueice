// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A private launcher directory whose `blueice-core` is a shell wrapper around
//! the real one, so a test can make chosen invocations misbehave or swap the
//! binary underneath a running launcher. The launcher finds `core` beside its
//! own executable, so the launcher, the real core, and its siblings are placed
//! (hard-linked) into one directory per test.

#![allow(dead_code)] // each test binary uses a different part of the rig

use blueice_ipc::{
    client_handshake, read_server_message, write_client_message, ClientMessage, ServerMessage,
};
use blueice_launcher::control::{
    read_control_reply, write_control_request, ControlReply, ControlRequest,
};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// Reads a live process's niceness through the platform's process listing.
pub fn niceness(pid: u32) -> i32 {
    let output = Command::new("ps")
        .args(["-o", "ni=", "-p", &pid.to_string()])
        .output()
        .expect("ps is needed for this test");
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .expect("a niceness")
}

pub fn assert_absolute_niceness(pid: u32, launcher_nice: i32, configured: i32) {
    let actual = niceness(pid);
    // The OS can deny an attempt to raise priority, leaving the child at
    // its inherited niceness.
    assert!(
        actual == configured || (configured < launcher_nice && actual == launcher_nice),
        "expected assistant niceness {configured}, got {actual} (launcher: {launcher_nice})"
    );
}

pub fn unique_dir(label: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("l-retry-{label}-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Hard-links `from` to `to` (so `current_exe` resolves inside the private
/// directory), copying only if the two are on different filesystems.
pub fn place(from: &Path, to: &Path) {
    if std::fs::hard_link(from, to).is_err() {
        std::fs::copy(from, to).unwrap();
    }
}

pub fn wait_for(path: &Path) -> bool {
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if path.exists() {
            return true;
        }
        thread::sleep(Duration::from_millis(20));
    }
    false
}

pub struct Rig {
    pub dir: PathBuf,
    pub child: Child,
    pub rendezvous: PathBuf,
    pub control: PathBuf,
    isolated_group: Option<libc::pid_t>,
}

impl Rig {
    /// `core_script` is the body run in place of `blueice-core`; it can read
    /// the invocation count in `$n` and must eventually `exec "$REAL" "$@"`.
    pub fn start(label: &str, core_script: &str) -> Rig {
        Self::start_with(label, core_script, &[])
    }

    /// [`Self::start`] with extra launcher arguments.
    pub fn start_with(label: &str, core_script: &str, extra_args: &[&str]) -> Rig {
        Self::start_with_group(label, core_script, extra_args, false)
    }

    /// Isolates descendants for fallback cleanup after lifecycle assertions.
    pub fn start_isolated(label: &str, core_script: &str, extra_args: &[&str]) -> Rig {
        Self::start_with_group(label, core_script, extra_args, true)
    }

    fn start_with_group(
        label: &str,
        core_script: &str,
        extra_args: &[&str],
        isolated: bool,
    ) -> Rig {
        let dir = unique_dir(label);
        let built = PathBuf::from(env!("CARGO_BIN_EXE_blueice-launcher"));
        let built_dir = built.parent().unwrap();
        place(&built, &dir.join("blueice-launcher"));
        place(
            &built_dir.join("blueice-ai-gatekeeper"),
            &dir.join("blueice-ai-gatekeeper"),
        );
        place(
            &built_dir.join("blueice-core"),
            &dir.join("blueice-core-real"),
        );
        // Readers poll during cutover: publish a whole count without a truncation window.
        let script = format!(
            "#!/bin/sh\nDIR=\"$(dirname \"$0\")\"\nREAL=\"$DIR/blueice-core-real\"\n\
             n=$(cat \"$DIR/count\" 2>/dev/null || echo 0)\nn=$((n+1))\necho $n > \"$DIR/count.$$\"\nmv \"$DIR/count.$$\" \"$DIR/count\"\n{core_script}\n"
        );
        let core = dir.join("blueice-core");
        std::fs::write(&core, script).unwrap();
        std::fs::set_permissions(&core, std::fs::Permissions::from_mode(0o755)).unwrap();

        let rendezvous = dir.join("rv.sock");
        let control = dir.join("ctl.sock");
        let mut command = Command::new(dir.join("blueice-launcher"));
        command
            .args(["--socket", rendezvous.to_str().unwrap()])
            .args(["--control-socket", control.to_str().unwrap()])
            .args(["--width", "320", "--height", "200"])
            .args(["--frame-dir", dir.join("frames").to_str().unwrap()])
            .args(extra_args);
        if isolated {
            command.process_group(0);
        }
        let child = command.spawn().expect("failed to start the launcher");
        let isolated_group = isolated.then_some(child.id() as libc::pid_t);
        let rig = Rig {
            dir,
            child,
            rendezvous,
            control,
            isolated_group,
        };
        assert!(wait_for(&rig.rendezvous), "the launcher never listened");
        assert!(
            wait_for(&rig.control),
            "the launcher never opened its control socket"
        );
        rig
    }

    pub fn invocations(&self) -> u32 {
        std::fs::read_to_string(self.dir.join("count"))
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    }

    pub fn cutover(&self) -> ControlReply {
        let mut control = self.control_client();
        write_control_request(&mut control, &ControlRequest::Cutover).unwrap();
        read_control_reply(&mut control).unwrap()
    }

    pub fn control_client(&self) -> UnixStream {
        let deadline = Instant::now() + Duration::from_secs(5);
        // The pathname may become visible just before the socket begins listening.
        loop {
            match UnixStream::connect(&self.control) {
                Ok(stream) => return stream,
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound
                    ) && Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(20));
                }
                Err(error) => panic!(
                    "failed to connect to the launcher control socket at {}: {error}",
                    self.control.display()
                ),
            }
        }
    }

    pub fn client(&self) -> UnixStream {
        let mut stream = UnixStream::connect(&self.rendezvous).unwrap();
        client_handshake(&mut stream).unwrap();
        stream
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        if let Ok(mut stream) = UnixStream::connect(&self.rendezvous) {
            let _ = client_handshake(&mut stream);
            let _ = write_client_message(&mut stream, &ClientMessage::Shutdown);
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline && self.child.try_wait().ok().flatten().is_none() {
                thread::sleep(Duration::from_millis(50));
            }
        }
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if let Some(group) = self.isolated_group {
            // The group was created atomically for this fixture's child alone.
            // Tests assert natural cleanup before this last-resort containment.
            unsafe {
                libc::kill(-group, libc::SIGKILL);
            }
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn open_credits(stream: &mut UnixStream) {
    write_client_message(
        stream,
        &ClientMessage::Navigate {
            url: "about:credits".into(),
        },
    )
    .unwrap();
    while !matches!(
        read_server_message(stream).unwrap(),
        ServerMessage::FrameReady { .. }
    ) {}
}

pub fn url_now(stream: &mut UnixStream) -> Option<String> {
    write_client_message(stream, &ClientMessage::GetRepresentation).unwrap();
    loop {
        if let ServerMessage::Representation(snapshot) = read_server_message(stream).unwrap() {
            return snapshot.url;
        }
    }
}
