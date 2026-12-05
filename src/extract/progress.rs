use eframe::egui;
use reader_core::Result;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc::{Receiver, TryRecvError},
    Arc,
};

pub(crate) struct Progress {
    section: AtomicUsize,
    cancelled: AtomicBool,
}

impl Progress {
    pub fn visit(&self, section: usize) -> Result<()> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err("Cancelled".into());
        }
        self.section.store(section, Ordering::Relaxed);
        Ok(())
    }
}

pub(crate) struct Job<T> {
    progress: Arc<Progress>,
    first: usize,
    last: usize,
    result: Receiver<Result<T>>,
}

impl<T: Send + 'static> Job<T> {
    pub fn start(
        ctx: &egui::Context,
        first: usize,
        last: usize,
        work: impl FnOnce(&Progress) -> Result<T> + Send + 'static,
    ) -> Self {
        let progress = Arc::new(Progress {
            section: AtomicUsize::new(first),
            cancelled: AtomicBool::new(false),
        });
        let running = progress.clone();
        let result = super::worker(ctx, move || work(&running));
        Self {
            progress,
            first,
            last,
            result,
        }
    }

    pub fn poll(&self) -> Option<Result<T>> {
        match self.result.try_recv() {
            Ok(done) => Some(done),
            Err(TryRecvError::Disconnected) => Some(Err("The background task stopped.".into())),
            Err(TryRecvError::Empty) => None,
        }
    }

    pub fn status(&self, ui: &mut egui::Ui, action: &str, unit: &str) {
        let current = self.progress.section.load(Ordering::Relaxed);
        display(ui, action, unit, self.first, current, self.last);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(150));
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.progress.cancelled.store(true, Ordering::Release);
    }
}

pub(super) fn display(
    ui: &mut egui::Ui,
    action: &str,
    unit: &str,
    first: usize,
    current: usize,
    last: usize,
) {
    let count = last - first + 1;
    let ordinal = current.clamp(first, last) - first + 1;
    ui.label(format!("{action} · {unit} {current}"));
    if count > 1 {
        ui.label(format!("({ordinal} of {count})"));
    }
}
