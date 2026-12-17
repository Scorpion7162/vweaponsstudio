//! Native pickers must pump messages outside GPUI. Recreating the COM apartment
//! for every picker also retains shell handles across repeated exports.
use super::{Job, JobResult};
use anyhow::Result;
use std::sync::{Arc, Mutex, mpsc};
use windows::Win32::{
    System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    },
    UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW,
        TranslateMessage, WM_APP,
    },
};

struct Sender {
    requests: mpsc::Sender<Request>,
    thread: u32,
}
impl Sender {
    fn wake(&self) -> bool {
        // SAFETY: the worker has created its message queue. No pointers cross threads.
        unsafe {
            PostThreadMessageW(self.thread, WM_APP, Default::default(), Default::default()).is_ok()
        }
    }
}
impl Drop for Sender {
    fn drop(&mut self) {
        // SAFETY: send a private shutdown message only to this apartment.
        unsafe {
            let _ = PostThreadMessageW(
                self.thread,
                WM_APP + 1,
                Default::default(),
                Default::default(),
            );
        }
    }
}
type Request = (Job, mpsc::Sender<Result<JobResult>>);

#[derive(Default)]
pub(super) struct DialogWorker {
    sender: Arc<Mutex<Option<Sender>>>,
}

impl DialogWorker {
    pub(super) fn job(&self, task: impl FnOnce() -> Result<JobResult> + Send + 'static) -> Job {
        let worker = self.sender.clone();
        Box::new(move || {
            // Only background jobs take this lock. Serialize requests through completion
            // so another picker cannot enter the shell while a modal dialog is active.
            let mut slot = worker
                .lock()
                .map_err(|_| anyhow::anyhow!("Dialog worker unavailable"))?;
            if slot.is_none() {
                let (send, receive) = mpsc::channel();
                let (ready, id) = mpsc::channel();
                std::thread::Builder::new()
                    .name("native-dialog".into())
                    .spawn(move || run(receive, ready))?;
                *slot = Some(Sender {
                    requests: send,
                    thread: id.recv()??,
                });
            }
            let (reply, result) = mpsc::channel();
            if let Some(send) = slot.as_ref()
                && send.requests.send((Box::new(task), reply)).is_ok()
                && send.wake()
                && let Ok(outcome) = result.recv()
            {
                return outcome;
            }
            // A panicking picker drops its reply channel. Never replay a partially
            // completed operation. Start a new apartment on the next request.
            *slot = None;
            anyhow::bail!("Native dialog failed")
        })
    }
}

fn run(requests: mpsc::Receiver<Request>, ready: mpsc::Sender<Result<u32>>) {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: created after successful initialization on this same thread.
            unsafe { CoUninitialize() };
        }
    }
    // SAFETY: the worker is a fresh thread. The guard balances both S_OK and S_FALSE.
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    if let Err(error) = init.ok() {
        let _ = ready.send(Err(error.into()));
        return;
    }
    let _apartment = Apartment;
    let mut msg = MSG::default();
    // SAFETY: initialize this thread's queue before publishing its ID.
    unsafe {
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        if ready
            .send(Ok(windows::Win32::System::Threading::GetCurrentThreadId()))
            .is_err()
        {
            return;
        }
    }
    loop {
        // The shell pumps messages during Show. Service its hidden windows between
        // pickers as well, including when no user interaction is pending.
        // SAFETY: read and dispatch only this thread's messages from initialized storage.
        if unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 <= 0 {
            return;
        }
        if msg.hwnd.0.is_null() && msg.message == WM_APP + 1 {
            return;
        }
        if msg.hwnd.0.is_null() && msg.message == WM_APP {
            if let Ok((task, reply)) = requests.try_recv() {
                let _ = reply.send(task());
            }
        } else {
            // SAFETY: GetMessageW initialized the message on this thread.
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

#[cfg(all(test, windows))]
mod dialog_tests {
    use super::{DialogWorker, JobResult};

    #[test]
    fn repeated_cancellation_reuses_one_isolated_apartment() {
        let worker = DialogWorker::default();
        let mut first = None;
        for _ in 0..32 {
            let (sender, receiver) = std::sync::mpsc::channel();
            let job = worker.job(move || {
                sender.send(std::thread::current().id())?;
                Ok(JobResult::DialogCancelled)
            });
            assert!(receiver.try_recv().is_err());
            assert!(matches!(job(), Ok(JobResult::DialogCancelled)));
            let current = receiver.recv().unwrap();
            assert_ne!(current, std::thread::current().id());
            assert_eq!(current, *first.get_or_insert(current));
        }
    }

    #[test]
    fn dialog_failure_does_not_prevent_retry() {
        let worker = DialogWorker::default();
        let failed = worker.job(|| anyhow::bail!("picker error"));
        assert_eq!(failed().err().unwrap().to_string(), "picker error");
        let panicked = worker.job(|| panic!("simulated dialog panic"));
        assert_eq!(
            panicked().err().unwrap().to_string(),
            "Native dialog failed"
        );
        let retry = worker.job(|| Ok(JobResult::DialogCompleted(Box::new(|_| Ok(())))));
        assert!(matches!(retry(), Ok(JobResult::DialogCompleted(_))));
    }
}
