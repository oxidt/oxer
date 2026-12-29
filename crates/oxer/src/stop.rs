//! Stopping a job and everything it started.
use std::time::Duration;

use tokio::process::Child;

#[cfg(unix)]
const GRACE: Duration = Duration::from_secs(10);

/// Stop the agent while leaving its sandbox supervisor alive to reap it.
/// Bubblewrap's --new-session puts the sandbox in a separate process group.
pub async fn stop(child: &mut Child, confined: bool) -> std::io::Result<()> {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        let pid = pid as i32;
        let mut signalled = std::collections::BTreeSet::new();
        let mut tick = tokio::time::interval(Duration::from_millis(100));
        let deadline = tokio::time::sleep(GRACE);
        tokio::pin!(deadline);
        let mut exited = false;
        loop {
            // A plain CLI may exit before other members of its process group.
            if exited && (confined || !group_alive(pid)) {
                return Ok(());
            }
            tokio::select! {
                status = child.wait(), if !exited => {
                    status?;
                    exited = true;
                }
                _ = tick.tick() => {
                    let first_signal = signalled.is_empty();
                    for group in agent_groups(pid, confined) {
                        if signalled.insert(group) {
                            unsafe { libc::kill(-group, libc::SIGTERM) };
                        }
                    }
                    if first_signal && !signalled.is_empty() {
                        deadline.as_mut().reset(tokio::time::Instant::now() + GRACE);
                    }
                }
                _ = &mut deadline => {
                    for group in agent_groups(pid, confined) {
                        unsafe { libc::kill(-group, libc::SIGKILL) };
                    }
                    if exited {
                        return Ok(());
                    }
                    break;
                }
            }
        }
    }
    child.kill().await
}

/// Kill what a command left running after it ended. `pid` was its process group.
pub(crate) fn kill_leftovers(pid: Option<u32>) {
    #[cfg(unix)]
    if let Some(pid) = pid {
        unsafe { libc::kill(-(pid as i32), libc::SIGKILL) };
    }
}

#[cfg(unix)]
fn group_alive(group: i32) -> bool {
    (unsafe { libc::kill(-group, 0) == 0 })
        || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(unix)]
fn agent_groups(pid: i32, confined: bool) -> Vec<i32> {
    if !confined {
        // Headless commands start in their own process group.
        return vec![pid];
    }
    #[cfg(target_os = "linux")]
    return descendants(pid)
        .into_iter()
        .map(|child| unsafe { libc::getpgid(child) })
        .filter(|&group| group > 0 && group != pid)
        .collect();
    #[cfg(not(target_os = "linux"))]
    Vec::new()
}

/// Every process below `pid`, parents before their children.
#[cfg(target_os = "linux")]
pub fn descendants(pid: i32) -> Vec<i32> {
    let mut result = Vec::new();
    let mut parents = vec![pid];
    while let Some(parent) = parents.pop() {
        let children = std::fs::read_to_string(format!("/proc/{parent}/task/{parent}/children"))
            .unwrap_or_default();
        for child in children
            .split_whitespace()
            .filter_map(|pid| pid.parse().ok())
        {
            result.push(child);
            parents.push(child);
        }
    }
    result
}
