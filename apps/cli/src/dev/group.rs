use std::process::{Output, Stdio};
use tokio::process::{Child, Command};

/// Own only groups created here. Dropping the future during Ctrl-C must also
/// stop rustc, build scripts and test binaries still holding output pipes.
pub(super) struct Group(#[cfg(unix)] u32);

impl Group {
    pub(super) fn spawn(command: &mut Command) -> std::io::Result<(Child, Self)> {
        #[cfg(unix)]
        command.process_group(0);
        let child = command.kill_on_drop(true).spawn()?;
        #[cfg(unix)]
        let pid = child
            .id()
            .ok_or_else(|| std::io::Error::other("missing child PID"))?;
        Ok((
            child,
            Self(
                #[cfg(unix)]
                pid,
            ),
        ))
    }
}

#[cfg(unix)]
impl Drop for Group {
    fn drop(&mut self) {
        let _ = signal_group(self.0, nix::sys::signal::Signal::SIGKILL);
    }
}

pub(super) async fn output(command: &mut Command) -> std::io::Result<Output> {
    let (child, _group) = Group::spawn(command.stdin(Stdio::null()).stdout(Stdio::piped()))?;
    child.wait_with_output().await
}

#[cfg(unix)]
pub(super) fn signal_group(pid: u32, signal: nix::sys::signal::Signal) -> nix::Result<()> {
    let pid = i32::try_from(pid).map_err(|_| nix::errno::Errno::EINVAL)?;
    if pid <= 0 {
        return Err(nix::errno::Errno::EINVAL);
    }
    nix::sys::signal::killpg(nix::unistd::Pid::from_raw(pid), signal)
}
