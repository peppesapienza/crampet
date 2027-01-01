//! Ctrl-C: the first cancels the command, so it stops its children in order (each in a process
//! group of its own, which the terminal's SIGINT doesn't reach); a second quits at once.

use tokio::sync::watch;

/// Whether Ctrl-C has been pressed, for a command that stops on its own.
#[derive(Debug, Clone)]
pub struct Interrupt {
    pressed: watch::Receiver<bool>,
}

impl Interrupt {
    /// One that's never pressed, for tests and commands run without a terminal's signals.
    pub fn never() -> Self {
        // Without a sender, `pressed` waits forever.
        let (_, pressed) = watch::channel(false);
        Self { pressed }
    }

    /// Listens for Ctrl-C from now on: the first press says `Stopping…` and sets this; the second
    /// exits 130. Needs a Tokio runtime.
    pub fn listen() -> std::io::Result<Self> {
        let (sender, pressed) = watch::channel(false);
        let mut signals = Signals::new()?;
        // The listener lives as long as the process: a signal can come at any point.
        tokio::spawn(async move {
            let mut count = 0;
            while signals.recv().await {
                count += 1;
                if count > 1 {
                    std::process::exit(130);
                }
                eprintln!("\nStopping… (Ctrl-C again to quit now)");
                let _ = sender.send(true);
            }
        });
        Ok(Self { pressed })
    }

    /// Also pressed when the terminal closes or the process is asked to end, for a command that
    /// waits with something running: either would leave it behind.
    #[must_use]
    pub fn or_terminated(self) -> Self {
        let Ok(mut termination) = Termination::new() else {
            return self;
        };
        let mut by_hand = self;
        let (sender, pressed) = watch::channel(false);
        // Lives as long as the process, like the listener.
        tokio::spawn(async move {
            tokio::select! {
                () = by_hand.pressed() => {}
                () = termination.received() => {}
            }
            let _ = sender.send(true);
            sender.closed().await;
        });
        Self { pressed }
    }

    /// Whether it has been pressed, for work that mustn't start after it.
    pub fn is_pressed(&self) -> bool {
        *self.pressed.borrow()
    }

    /// Returns once Ctrl-C has been pressed.
    pub async fn pressed(&mut self) {
        if self.pressed.wait_for(|pressed| *pressed).await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

/// Registered when made, so a Ctrl-C right after `listen` isn't the default's (an exit).
#[cfg(unix)]
struct Signals(tokio::signal::unix::Signal);

#[cfg(unix)]
impl Signals {
    fn new() -> std::io::Result<Self> {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt()).map(Self)
    }

    async fn recv(&mut self) -> bool {
        self.0.recv().await.is_some()
    }
}

#[cfg(unix)]
struct Termination {
    hangup: tokio::signal::unix::Signal,
    terminate: tokio::signal::unix::Signal,
}

#[cfg(unix)]
impl Termination {
    fn new() -> std::io::Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};
        Ok(Self {
            hangup: signal(SignalKind::hangup())?,
            terminate: signal(SignalKind::terminate())?,
        })
    }

    async fn received(&mut self) {
        tokio::select! {
            _ = self.hangup.recv() => {}
            _ = self.terminate.recv() => {}
        }
    }
}

#[cfg(windows)]
struct Termination(tokio::signal::windows::CtrlClose);

#[cfg(windows)]
impl Termination {
    fn new() -> std::io::Result<Self> {
        tokio::signal::windows::ctrl_close().map(Self)
    }

    async fn received(&mut self) {
        self.0.recv().await;
    }
}

#[cfg(windows)]
struct Signals(tokio::signal::windows::CtrlC);

#[cfg(windows)]
impl Signals {
    fn new() -> std::io::Result<Self> {
        tokio::signal::windows::ctrl_c().map(Self)
    }

    async fn recv(&mut self) -> bool {
        self.0.recv().await.is_some()
    }
}
