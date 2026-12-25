//! Poll a one-shot task and release its slot on every terminal outcome.
use std::sync::mpsc::{Receiver, TryRecvError};

pub(crate) fn poll<T>(slot: &mut Option<Receiver<T>>) -> Option<Result<T, String>> {
    let result = match slot.as_ref()?.try_recv() {
        Ok(value) => Ok(value),
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => Err("The background task was interrupted.".into()),
    };
    *slot = None;
    Some(result)
}
pub(crate) fn result<T>(
    slot: &mut Option<Receiver<Result<T, String>>>,
) -> Option<Result<T, String>> {
    poll(slot).map(Result::flatten)
}
