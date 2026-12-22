// SPDX-License-Identifier: AGPL-3.0-or-later
//! Values the main thread hands to the audio thread without a lock: three cells, of which each side owns one and swaps
//! it with the third. The audio thread always gets the newest value, and what it leaves in its cell goes back with the
//! swap, so the main thread is the one to drop it.
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicUsize, Ordering::*};
use std::sync::Arc;

/// Set in `middle` while its cell holds a value the receiver has not taken.
const NEW: usize = 4;

struct Shared<T> {
    cells: [UnsafeCell<T>; 3],
    middle: AtomicUsize,
}
// SAFETY: a cell is reached only by the side whose index names it, and the indices change hands by swapping `middle`
// (acquire and release)
unsafe impl<T: Send> Sync for Shared<T> {}

pub struct Sender<T> {
    shared: Arc<Shared<T>>,
    own: usize,
}

pub struct Receiver<T> {
    shared: Arc<Shared<T>>,
    own: usize,
}

pub fn swap<T>(mut empty: impl FnMut() -> T) -> (Sender<T>, Receiver<T>) {
    let cells = std::array::from_fn(|_| UnsafeCell::new(empty()));
    let shared = Arc::new(Shared { cells, middle: AtomicUsize::new(1) });
    (Sender { shared: shared.clone(), own: 0 }, Receiver { shared, own: 2 })
}

impl<T> Sender<T> {
    fn cell(&mut self) -> &mut T {
        // SAFETY: the sender's own cell
        unsafe { &mut *self.shared.cells[self.own].get() }
    }
    /// Sends a value; drops the one in the cell it takes.
    pub fn send(&mut self, value: T) {
        *self.cell() = value;
        self.own = self.shared.middle.swap(self.own | NEW, AcqRel) & !NEW;
    }
    /// Empties the two cells the receiver does not have. False, and nothing done, while the last value sent waits.
    pub fn clear(&mut self, mut empty: impl FnMut() -> T) -> bool {
        if self.shared.middle.load(Acquire) & NEW != 0 {
            return false;
        }
        *self.cell() = empty();
        // the receiver leaves `middle` alone while nothing is new
        self.own = self.shared.middle.swap(self.own, AcqRel);
        *self.cell() = empty();
        true
    }
}

impl<T> Receiver<T> {
    pub fn pending(&self) -> bool {
        self.shared.middle.load(Acquire) & NEW != 0
    }
    /// The receiver's cell: the value it took last.
    pub fn current(&mut self) -> &mut T {
        // SAFETY: the receiver's own cell
        unsafe { &mut *self.shared.cells[self.own].get() }
    }
    /// Takes the newest value and gives back the current cell with what it holds. Call it when one is pending.
    pub fn take(&mut self) -> &mut T {
        self.own = self.shared.middle.swap(self.own, AcqRel) & !NEW;
        self.current()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sender_gets_everything_back() {
        let value = Arc::new(());
        let (mut tx, mut rx) = swap(|| None);
        assert!(!rx.pending());
        tx.send(Some(value.clone()));
        assert!(rx.pending() && !tx.clear(|| None));
        let playing = rx.take().take();
        assert!(playing.is_some() && !rx.pending());
        tx.send(None);
        *rx.current() = playing;
        assert!(rx.take().is_none());
        assert_eq!(Arc::strong_count(&value), 2);
        assert!(tx.clear(|| None));
        assert_eq!(Arc::strong_count(&value), 1);
    }

    #[test]
    fn the_newest_value_arrives() {
        let (mut tx, mut rx) = swap(|| 0u64);
        std::thread::scope(|s| {
            s.spawn(move || (1..=20_000).for_each(|x| tx.send(x)));
            let mut last = 0;
            while last < 20_000 {
                if rx.pending() {
                    let x = *rx.take();
                    assert!(x > last);
                    last = x;
                }
            }
        });
    }
}
