use super::{DesktopRequests, Dispatch, Event, ExitAction, ToWindow, WindowCaller, WindowProcess};
use async_executor::{LocalExecutor, Task};
use patina_desktop_protocol::{MAX_PENDING, RequestError, WindowRequest};
use std::rc::Rc;

/// CLI and window requests share the same concurrency limit and shutdown barrier.
#[derive(Default)]
pub(super) struct Requests(Vec<Task<()>>);

pub(super) enum Outcome {
    Scheduled,
    Handled,
    Exit(ExitAction),
}

impl Requests {
    pub(super) fn idle(&self) -> bool {
        self.0.iter().all(Task::is_finished)
    }

    fn full(&mut self) -> bool {
        self.0.retain(|task| !task.is_finished());
        self.0.len() >= MAX_PENDING
    }

    pub(super) async fn drain(&mut self) {
        for task in self.0.drain(..) {
            task.await;
        }
    }

    pub(super) async fn cli(
        &mut self,
        executor: &LocalExecutor<'_>,
        requests: &Rc<DesktopRequests>,
        events: &async_channel::Sender<Event>,
        call: crate::cli::Call,
    ) {
        use patina_cli_protocol::{Error, Reply, Request};
        if !requests.cli.accepts(call.generation) || call.result.is_closed() {
            let _ = call.result.send(Reply::fail(Error::Unavailable));
        } else if self.full() {
            let _ = call.result.send(Reply::fail(Error::Busy));
        } else if matches!(call.request, Request::Pause | Request::Resume) {
            let _ = call.result.send(requests.handle_cli(call.request).await);
        } else {
            let requests = Rc::clone(requests);
            let notify = matches!(call.request, Request::Apply { .. }).then(|| events.clone());
            self.0.push(executor.spawn(async move {
                let reply = requests.handle_cli(call.request).await;
                if let Some(events) = notify
                    && reply.data["changes_history"] == true
                {
                    let _ = events.try_send(Event::ClassificationChanged);
                }
                let _ = call.result.send(reply);
            }));
        }
    }

    pub(super) async fn window(
        &mut self,
        executor: &LocalExecutor<'_>,
        requests: &Rc<DesktopRequests>,
        current: &WindowProcess,
        request_id: u64,
        request: WindowRequest,
    ) -> Outcome {
        let tx = current.tx.clone();
        let caller = WindowCaller {
            main_hwnd: current.main_hwnd,
            pid: current.child.id(),
        };
        if let Err(error) = caller.authorize(&request) {
            let _ = tx.send(ToWindow::answer(request_id, Err(error)));
            return Outcome::Handled;
        }
        let dispatch = Dispatch::for_request(&request);
        if dispatch != Dispatch::Parallel {
            if matches!(dispatch, Dispatch::ReplaceDatabase | Dispatch::Install)
                || matches!(request, WindowRequest::SavePreferences(..))
            {
                self.drain().await;
            }
            let result = requests.handle(request).await;
            let next = dispatch.exit_after(&result);
            let _ = tx.send(ToWindow::answer(request_id, result));
            return next.map_or(Outcome::Handled, Outcome::Exit);
        }
        if self.full() {
            let _ = tx.send(ToWindow::Answer(request_id, Err(RequestError::Busy)));
            return Outcome::Handled;
        }
        let requests = Rc::clone(requests);
        self.0.push(executor.spawn(async move {
            let result = requests.handle(request).await;
            let _ = tx.send(ToWindow::answer(request_id, result));
        }));
        Outcome::Scheduled
    }
}

#[test]
fn pending_requests_share_capacity_and_finish_before_the_barrier_returns() {
    use std::cell::Cell;
    let executor = LocalExecutor::new();
    let mut pending = Requests::default();
    let completed = Rc::new(Cell::new(0));
    for _ in 0..MAX_PENDING {
        let count = completed.clone();
        pending
            .0
            .push(executor.spawn(async move { count.set(count.get() + 1) }));
    }
    assert!(pending.full());
    assert!(!pending.idle());
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(executor.run(pending.drain()));
    assert_eq!(completed.get(), MAX_PENDING);
    assert!(pending.idle());
    assert!(!pending.full());
}
