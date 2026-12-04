//! A one-shot future over wgpu's callbacks, for the browser, where waiting
//! means returning to the event loop.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

type Shared<T> = Arc<Mutex<(Option<T>, Option<Waker>)>>;

pub(crate) struct Sender<T>(Shared<T>);
pub(crate) struct Receiver<T>(Shared<T>);

pub(crate) fn signal<T>() -> (Sender<T>, Receiver<T>) {
    let s: Shared<T> = Arc::new(Mutex::new((None, None)));
    (Sender(s.clone()), Receiver(s))
}

impl<T> Sender<T> {
    pub(crate) fn send(self, value: T) {
        let mut s = self.0.lock().expect("signal lock");
        s.0 = Some(value);
        if let Some(w) = s.1.take() {
            w.wake();
        }
    }
}

impl<T> Future for Receiver<T> {
    type Output = T;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        let mut s = self.0.lock().expect("signal lock");
        match s.0.take() {
            Some(v) => Poll::Ready(v),
            None => {
                s.1 = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}
