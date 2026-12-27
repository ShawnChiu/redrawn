//! The connection to redrawn, on a thread of its own. It is tried again and again for as long as the panel is open.
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use redrawn_config::pipe::{Ask, Client, Failed, Report};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

/// Between two tries. One that finds nobody costs next to nothing.
const AGAIN: Duration = Duration::from_millis(500);
/// So often another panel has to be in the way before that is said. One that has just been closed is for a moment.
const BUSY: u32 = 4;
/// After a connection has ended, so that one that always ends does not keep a processor busy.
const SOON: Duration = Duration::from_millis(200);

#[derive(Debug, PartialEq)]
pub enum News {
    Here,
    Gone(Why),
    Report(Report),
}

/// Why there is no connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    NotRunning,
    OtherVersion,
    /// Another panel has it.
    Busy,
    /// It is not the user's own.
    Stranger,
    Unreachable,
}

#[derive(Clone, Default)]
pub struct Link(Arc<Mutex<Option<Client>>>);

impl Link {
    /// To the redrawn that was started with this name, or else to that of the user.
    pub fn start(name: Option<String>) -> (Self, UnboundedReceiver<News>) {
        let link = Self::default();
        let (tell, news) = unbounded();
        let its = link.clone();
        thread::spawn(move || its.stay(name.as_deref(), &tell));
        (link, news)
    }

    /// Does nothing without a connection.
    pub fn ask(&self, ask: Ask) {
        if let Some(client) = &*self.0.lock().unwrap() {
            client.ask(ask);
        }
    }

    fn stay(&self, name: Option<&str>, tell: &UnboundedSender<News>) {
        let (mut said, mut busy) = (None, 0);
        while !tell.is_closed() {
            let found = match name {
                Some(name) => Client::connect_to(name),
                None => Client::connect(),
            };
            let why = match found {
                Ok((client, reports)) => {
                    *self.0.lock().unwrap() = Some(client);
                    let _ = tell.unbounded_send(News::Here);
                    for report in reports {
                        let _ = tell.unbounded_send(News::Report(report));
                    }
                    *self.0.lock().unwrap() = None;
                    said = None;
                    // Whether it has ended or not, the next try will show.
                    thread::sleep(SOON);
                    continue;
                }
                Err(Failed::Absent) => Why::NotRunning,
                Err(Failed::Version(_)) => Why::OtherVersion,
                Err(Failed::Busy) => Why::Busy,
                Err(Failed::Stranger) => Why::Stranger,
                Err(Failed::Broken(_)) => Why::Unreachable,
            };
            busy = if why == Why::Busy { busy + 1 } else { 0 };
            if said != Some(why) && !(1..BUSY).contains(&busy) {
                said = Some(why);
                let _ = tell.unbounded_send(News::Gone(why));
            }
            thread::sleep(AGAIN);
        }
    }
}
