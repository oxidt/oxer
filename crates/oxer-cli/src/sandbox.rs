//! Confinement of the model's commands on this machine.
//!
//! Commands run in the checkout with no network. They can write only to the
//! checkout (not its .git) and to a private HOME and TMPDIR, which start empty
//! and persist between commands. Your home directory is
//! not readable, except the checkout, your rustup toolchains and
//! `~/.cargo/bin`. The environment starts empty: the API key never reaches the
//! shell. Cargo gets a private CARGO_HOME and works offline.
//!
//! macOS uses sandbox-exec, closed by default, and also hides terminals, other
//! programs' temp files and other volumes; Linux bubblewrap with an empty
//! root and only system directories (bubblewrap needs unprivileged user
//! namespaces).
use std::path::{Path, PathBuf};

use tokio::process::Command;

pub struct Confined {
    checkout: PathBuf,
    /// Real paths, read-only inside.
    home: PathBuf,
    rustup: PathBuf,
    cargo_bin: PathBuf,
    /// The private HOME and TMPDIR, in `_dir`.
    private: PathBuf,
    /// A new directory only you can open, removed on drop.
    _dir: tempfile::TempDir,
}

impl Confined {
    pub fn new(checkout: &Path) -> Result<Self, String> {
        let home = std::env::var("HOME").map_err(|_| "HOME is not set")?;
        Self::with_home(checkout, home.into())
    }

    fn with_home(checkout: &Path, home: PathBuf) -> Result<Self, String> {
        let var = |name: &str, default: &str| {
            std::env::var(name)
                .map(PathBuf::from)
                .unwrap_or_else(|_| home.join(default))
        };
        let rustup = var("RUSTUP_HOME", ".rustup");
        let cargo_bin = var("CARGO_HOME", ".cargo").join("bin");
        let private = tempfile::Builder::new()
            .prefix("oxer-")
            .tempdir()
            .map_err(|e| format!("private HOME: {e}"))?;
        for dir in ["home/.cargo", "tmp"] {
            std::fs::create_dir_all(private.path().join(dir))
                .map_err(|e| format!("private HOME: {e}"))?;
        }
        let real = |p: PathBuf| std::fs::canonicalize(&p).unwrap_or(p);
        Ok(Self {
            checkout: real(checkout.to_owned()),
            home: real(home),
            rustup: real(rustup),
            cargo_bin: real(cargo_bin),
            private: real(private.path().to_owned()),
            _dir: private,
        })
    }

    fn env(&self, home: &Path, tmp: &Path) -> Vec<(&'static str, String)> {
        let s = |p: &Path| p.display().to_string();
        vec![
            // Homebrew keeps rustup's cargo out of its own bin directory.
            (
                "PATH",
                format!(
                    "{}:/opt/homebrew/bin:/opt/homebrew/opt/rustup/bin:/usr/local/bin:\
                     /usr/local/opt/rustup/bin:/usr/bin:/bin:/usr/sbin:/sbin",
                    s(&self.cargo_bin)
                ),
            ),
            ("HOME", s(home)),
            ("TMPDIR", s(tmp)),
            ("CARGO_HOME", s(&home.join(".cargo"))),
            ("RUSTUP_HOME", s(&self.rustup)),
            ("CARGO_NET_OFFLINE", "true".into()),
            ("RUSTUP_AUTO_INSTALL", "0".into()),
            ("LANG", "C.UTF-8".into()),
            ("TERM", "dumb".into()),
        ]
    }
}

// Closed by default (Codex's base), then: read the system but not your home,
// other users, other programs' temp files or other volumes; write only the
// checkout and the private dirs. No network rule: denied.
// Devices are closed too. A command that detaches from its terminal could
// otherwise read what you type there; only terminals it opened itself are left.
// In your home even metadata is hidden, except the checkout's ancestors, so
// cargo and git see no `~/.cargo/config.toml` rather than an unreadable one.
#[cfg(target_os = "macos")]
const FILES: &str = r#"
(allow file-read*)
(deny file-read*
  (subpath (param "HOME"))
  (subpath "/Users")
  (subpath "/Volumes")
  (subpath "/private/tmp")
  (subpath "/private/var/folders"))
(deny file-read-data file-ioctl (subpath "/dev"))
(allow file-read-data
  (literal "/dev")
  (literal "/dev/null")
  (literal "/dev/zero")
  (literal "/dev/random")
  (literal "/dev/urandom")
  (literal "/dev/dtracehelper")
  (literal "/dev/ptmx")
  (regex #"^/dev/fd/"))
(allow file-ioctl (literal "/dev/ptmx") (literal "/dev/dtracehelper"))
(allow file-read-data file-ioctl
  (require-all
    (regex #"^/dev/ttys[0-9]+")
    (extension "com.apple.sandbox.pty")))
(allow file-read*
  (subpath (param "CHECKOUT"))
  (subpath (param "PRIVATE"))
  (subpath (param "RUSTUP"))
  (subpath (param "CARGO_BIN")))
(allow file-read-metadata
  (path-ancestors (param "CHECKOUT"))
  (path-ancestors (param "PRIVATE"))
  (path-ancestors (param "RUSTUP"))
  (path-ancestors (param "CARGO_BIN")))
(allow file-write* (subpath (param "CHECKOUT")) (subpath (param "PRIVATE")))
(deny file-write* (subpath (param "GIT")))
(allow file-write-data
  (literal "/dev/zero")
  (literal "/dev/dtracehelper")
  (regex #"^/dev/fd/"))
"#;

#[cfg(target_os = "macos")]
impl oxer::Sandbox for Confined {
    fn command(&self, argv: &[String]) -> Result<Command, String> {
        let mut cmd = Command::new("/usr/bin/sandbox-exec");
        cmd.arg("-p")
            .arg([include_str!("seatbelt_base.sbpl"), FILES].concat());
        for (key, path) in [
            ("CHECKOUT", &self.checkout),
            ("PRIVATE", &self.private),
            ("HOME", &self.home),
            ("RUSTUP", &self.rustup),
            ("CARGO_BIN", &self.cargo_bin),
            ("GIT", &self.checkout.join(".git")),
        ] {
            cmd.arg("-D").arg(format!("{key}={}", path.display()));
        }
        cmd.args(argv)
            .current_dir(&self.checkout)
            .env_clear()
            .envs(self.env(&self.private.join("home"), &self.private.join("tmp")));
        Ok(cmd)
    }
}

#[cfg(target_os = "linux")]
impl oxer::Sandbox for Confined {
    fn command(&self, argv: &[String]) -> Result<Command, String> {
        let mut cmd = Command::new("bwrap");
        // An empty root with only system directories: no /run, /var or other
        // host sockets.
        cmd.args(["--ro-bind", "/usr", "/usr", "--ro-bind", "/etc", "/etc"]);
        for dir in ["/bin", "/sbin", "/lib", "/lib32", "/lib64"] {
            cmd.args(["--ro-bind-try", dir, dir]);
        }
        // The private HOME replaces yours at the same path; both persist
        // between commands.
        cmd.args(["--dev", "/dev", "--proc", "/proc"])
            .arg("--bind")
            .arg(self.private.join("tmp"))
            .arg("/tmp")
            .arg("--bind")
            .arg(self.private.join("home"))
            .arg(&self.home);
        for dir in [&self.rustup, &self.cargo_bin] {
            cmd.arg("--ro-bind-try").arg(dir).arg(dir);
        }
        cmd.arg("--bind").arg(&self.checkout).arg(&self.checkout);
        let git = self.checkout.join(".git");
        cmd.arg("--ro-bind-try").arg(&git).arg(&git);
        cmd.args([
            "--unshare-all",
            "--new-session",
            "--die-with-parent",
            "--clearenv",
        ])
        .arg("--chdir")
        .arg(&self.checkout);
        for (key, value) in self.env(&self.home, Path::new("/tmp")) {
            cmd.args(["--setenv", key]).arg(value);
        }
        cmd.arg("--").args(argv).env_clear();
        Ok(cmd)
    }

    // --new-session puts the command in its own process group inside bwrap.
    fn stop(
        &self,
        child: &mut tokio::process::Child,
    ) -> impl Future<Output = std::io::Result<()>> + Send {
        oxer::stop::stop(child, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxer::Sandbox;

    async fn sh(sandbox: &Confined, script: &str) -> bool {
        let argv = ["bash".into(), "-c".into(), script.to_owned()];
        let out = sandbox.command(&argv).unwrap().output().await.unwrap();
        // Shown when an assertion fails.
        eprintln!(
            "$ {script}\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        out.status.success()
    }

    /// A new terminal and its path.
    #[cfg(target_os = "macos")]
    fn terminal() -> (std::os::fd::OwnedFd, String) {
        use std::os::fd::FromRawFd;
        unsafe {
            let master = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY);
            assert!(master >= 0 && libc::grantpt(master) == 0 && libc::unlockpt(master) == 0);
            let name = std::ffi::CStr::from_ptr(libc::ptsname(master));
            let name = name.to_str().unwrap().to_owned();
            (std::os::fd::OwnedFd::from_raw_fd(master), name)
        }
    }

    #[tokio::test]
    #[cfg_attr(target_os = "linux", ignore = "needs bubblewrap")]
    async fn commands_reach_only_the_checkout_and_private_dirs() {
        let root = std::env::temp_dir().join(format!("oxer-test-{}", std::process::id()));
        let home = root.join("home");
        let checkout = home.join("repo");
        std::fs::create_dir_all(checkout.join(".git")).unwrap();
        std::fs::create_dir_all(home.join(".cargo")).unwrap();
        std::fs::write(home.join("secret"), "x").unwrap();
        // Cargo reads this walking up from the checkout, unless it is hidden.
        std::fs::write(home.join(".cargo/config.toml"), "not [[ toml").unwrap();
        let sandbox = Confined::with_home(&checkout, home.clone()).unwrap();

        assert!(
            sh(
                &sandbox,
                "echo hi > out && echo 1 > $HOME/a && echo 2 > $TMPDIR/b"
            )
            .await
        );
        assert!(sh(&sandbox, "cat out $HOME/a $TMPDIR/b").await);
        assert!(
            sh(
                &sandbox,
                r#"test -z "$USER$SSH_AUTH_SOCK" && test "$CARGO_NET_OFFLINE" = true"#
            )
            .await
        );
        assert!(!sh(&sandbox, &format!("cat {}", home.join("secret").display())).await);
        // Nor another program's temp file.
        std::fs::write(root.join("temp"), "x").unwrap();
        assert!(!sh(&sandbox, &format!("cat {}", root.join("temp").display())).await);
        // Linux succeeds into its private /tmp; either way nothing reaches the host.
        let outside = root.join("outside");
        sh(&sandbox, &format!("touch {}", outside.display())).await;
        assert!(!outside.exists());
        // Git hooks and config would run unconfined the next time you use git.
        sh(&sandbox, "touch .git/config").await;
        assert!(!checkout.join(".git/config").exists());
        assert!(!sh(&sandbox, "exec 3<>/dev/tcp/1.1.1.1/53").await);
        // The Docker socket is root on the host; macOS denies connecting, Linux has no /var/run.
        let docker = "curl -sf --max-time 2 --unix-socket /var/run/docker.sock http://d/_ping";
        assert!(!sh(&sandbox, docker).await);
        #[cfg(target_os = "macos")]
        {
            // Keychain services are closed (outside, this lists the System keychain).
            assert!(!sh(&sandbox, "security list-keychains").await);
            // Someone else's terminal can't be opened, its own can.
            let (_master, terminal) = terminal();
            assert!(!sh(&sandbox, &format!("exec 3<{terminal}")).await);
            assert!(sh(&sandbox, "script -q /dev/null test -t 0 </dev/null").await);
        }
        assert!(
            sh(
                &sandbox,
                "cargo new -q --vcs none t && cd t && cargo build -q --offline"
            )
            .await
        );

        drop(sandbox);
        std::fs::remove_dir_all(root).unwrap();
    }
}
