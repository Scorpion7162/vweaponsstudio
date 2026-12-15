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
        DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage, WM_QUIT,
    },
};

type Request = (Job, mpsc::Sender<Result<JobResult>>);

#[derive(Default)]
pub(super) struct DialogWorker {
    sender: Arc<Mutex<Option<mpsc::Sender<Request>>>>,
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
                std::thread::Builder::new()
                    .name("native-dialog".into())
                    .spawn(move || run(receive))?;
                *slot = Some(send);
            }
            let (reply, result) = mpsc::channel();
            if let Some(send) = slot.as_ref()
                && send.send((Box::new(task), reply)).is_ok()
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

fn run(requests: mpsc::Receiver<Request>) {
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
        if let Ok((_, reply)) = requests.recv() {
            let _ = reply.send(Err(error.into()));
        }
        return;
    }
    let _apartment = Apartment;
    loop {
        // The shell pumps messages during Show. Service its hidden windows between
        // pickers as well, including when no user interaction is pending.
        let mut msg = MSG::default();
        // SAFETY: read and dispatch only this thread's messages from initialized storage.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    return;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        match requests.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok((task, reply)) => {
                let _ = reply.send(task());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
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
