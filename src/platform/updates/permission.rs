//! WinSparkle waits synchronously for a decision on its own thread.
use crate::updates::Event;
use std::sync::{Mutex, mpsc};

pub(super) struct Permissions {
    next: usize,
    reply: Option<mpsc::SyncSender<bool>>,
    closing: bool,
}
impl Permissions {
    pub(super) const fn new() -> Self {
        Self {
            next: 0,
            reply: None,
            closing: false,
        }
    }
    pub(super) fn ask(queue: &Mutex<Self>, sink: &mpsc::Sender<Event>) -> bool {
        let (tx, rx) = mpsc::sync_channel(1);
        let Ok(mut state) = queue.lock() else {
            return false;
        };
        if state.closing || state.reply.is_some() {
            return false;
        }
        state.next += 1;
        if sink.send(Event::Permit(state.next)).is_err() {
            return false;
        }
        state.reply = Some(tx);
        drop(state);
        rx.recv().unwrap_or(false)
    }
    pub(super) fn answer(&mut self, id: usize, allow: bool) {
        if id == self.next
            && let Some(reply) = self.reply.take()
        {
            let _ = reply.send(allow);
        }
    }
    pub(super) fn close(&mut self) {
        self.closing = true;
        self.answer(self.next, false);
    }
}

#[test]
fn each_native_request_receives_its_own_answer_even_on_close() {
    let queue = Mutex::new(Permissions::new());
    let (tx, rx) = mpsc::channel();
    std::thread::scope(|s| {
        for (i, expected) in [(1, false), (2, true), (3, false)] {
            let reply = s.spawn(|| Permissions::ask(&queue, &tx));
            assert!(matches!(rx.recv(),Ok(Event::Permit(n)) if n==i));
            assert!(!Permissions::ask(&queue, &tx));
            let mut state = queue.lock().unwrap();
            state.answer(i - 1, !expected);
            if i == 3 {
                state.close()
            } else {
                state.answer(i, expected)
            }
            state.answer(i, !expected);
            assert_eq!(reply.join().unwrap(), expected);
        }
    });
    assert!(!Permissions::ask(&queue, &tx));
}
