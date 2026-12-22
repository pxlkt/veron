//! A helper process that speaks one JSON message per line on its standard
//! streams. Two threads own the blocking pipes, so the frame thread only
//! ever touches the queues.
use anyhow::{Context, Result};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    cell::Cell,
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
    time::Duration,
};

/// How long a helper gets to leave on its own before it is stopped.
const GRACE: Duration = Duration::from_secs(1);
const GRACE_STEP: Duration = Duration::from_millis(25);

pub struct Link<Request, Message> {
    child: Child,
    tx: Sender<Request>,
    rx: Receiver<Message>,
    /// Sent when the link is dropped.
    quit: Option<Request>,
    closed: Cell<bool>,
}
impl<Request, Message> Link<Request, Message>
where
    Request: Serialize + Send + 'static,
    Message: DeserializeOwned + Send + 'static,
{
    /// `name` prefixes what the helper says that is not a message.
    pub fn spawn(name: &'static str, mut command: Command, quit: Request) -> Result<Self> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut stdin = child.stdin.take().context("helper stdin")?;
        let stdout = child.stdout.take().context("helper stdout")?;
        let (tx, requests) = mpsc::channel::<Request>();
        let (messages, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for request in requests {
                let Ok(line) = serde_json::to_string(&request) else {
                    continue;
                };
                if writeln!(stdin, "{line}").is_err() {
                    break;
                }
            }
        });
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                match serde_json::from_str(&line) {
                    Ok(message) => {
                        if messages.send(message).is_err() {
                            break;
                        }
                    }
                    Err(e) => eprintln!("{name}: {e}: {line}"),
                }
            }
        });
        Ok(Self {
            child,
            tx,
            rx,
            quit: Some(quit),
            closed: Cell::new(false),
        })
    }
    pub fn send(&self, request: Request) {
        let _ = self.tx.send(request);
    }
    /// For whoever has something to send from another thread.
    pub fn requests(&self) -> Sender<Request> {
        self.tx.clone()
    }
    pub fn receive(&self) -> Option<Message> {
        match self.rx.try_recv() {
            Ok(message) => Some(message),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.closed.set(true);
                None
            }
        }
    }
    /// The helper closed its output and everything it said has been received.
    pub fn closed(&self) -> bool {
        self.closed.get()
    }
}
impl<Request, Message> Drop for Link<Request, Message> {
    fn drop(&mut self) {
        if let Some(quit) = self.quit.take() {
            let _ = self.tx.send(quit);
        }
        let mut waited = Duration::ZERO;
        while waited < GRACE {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(GRACE_STEP);
            waited += GRACE_STEP
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
