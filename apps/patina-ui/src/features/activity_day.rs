use crate::client::Client;
use chrono::{Local, NaiveDate};
use futures::channel::oneshot;
use gpui_kit::{App, Entity};
use patina_activity_model::Locale;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct PageCommit(Option<oneshot::Receiver<()>>);

impl PageCommit {
    pub(super) fn awaiting_click(&self) -> bool {
        self.0.is_some()
    }

    pub(super) fn committed(&mut self) -> Result<bool, oneshot::Canceled> {
        if let Some(signal) = self.0.as_mut() {
            if signal.try_recv()?.is_none() {
                return Ok(false);
            }
            self.0 = None;
        }
        Ok(true)
    }

    pub(super) async fn wait(&mut self) -> bool {
        match self.0.take() {
            Some(commit) => commit.await.is_ok(),
            None => true,
        }
    }
}

pub(crate) struct PressedDay<T> {
    started: Instant,
    day: NaiveDate,
    version: (Locale, u64),
    commit: oneshot::Sender<()>,
    view: Entity<T>,
}

impl<T: 'static> PressedDay<T> {
    pub(super) fn new(
        client: &Client,
        day: NaiveDate,
        make: impl FnOnce(PageCommit) -> Entity<T>,
    ) -> Self {
        let (commit, signal) = oneshot::channel();
        Self {
            started: Instant::now(),
            day,
            version: (client.locale.get(), client.activity_revision.get()),
            commit,
            view: make(PageCommit(Some(signal))),
        }
    }

    pub(super) fn commit(
        self,
        client: &Client,
        day: NaiveDate,
        failed: impl FnOnce(&T) -> bool,
        cx: &App,
    ) -> Option<Entity<T>> {
        if day != Local::now().date_naive() {
            return None;
        }
        self.commit_for_date(client, day, failed, cx)
    }

    pub(super) fn commit_for_date(
        self,
        client: &Client,
        day: NaiveDate,
        failed: impl FnOnce(&T) -> bool,
        cx: &App,
    ) -> Option<Entity<T>> {
        if self.day != day
            || self.version != (client.locale.get(), client.activity_revision.get())
            || self.started.elapsed() >= Duration::from_secs(30)
            || failed(self.view.read(cx))
        {
            return None;
        }
        let _ = self.commit.send(());
        Some(self.view)
    }
}

#[cfg(all(test, feature = "test-support"))]
#[gpui_kit::test]
fn held_day_expires_at_the_age_limit_or_calendar_change(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::AppContext;
    let (client, _) = Client::test_connection();
    let today = Local::now().date_naive();
    cx.update(|cx| {
        let mut expired = PressedDay::new(&client, today, |_| cx.new(|_| ()));
        expired.started -= Duration::from_secs(30);
        assert!(expired.commit(&client, today, |_| false, cx).is_none());
        let yesterday = today.pred_opt().unwrap();
        let previous = PressedDay::new(&client, yesterday, |_| cx.new(|_| ()));
        assert!(previous.commit(&client, today, |_| false, cx).is_none());
    });
}

#[cfg(all(test, feature = "test-support"))]
#[gpui_kit::test]
fn pressing_a_cold_sidebar_day_dispatches_before_the_executor_runs(
    cx: &mut gpui_kit::TestAppContext,
) {
    use crate::windows::main::MainWindow;
    use gpui_kit::{AppContext, InputEvent, MouseButton, MouseDownEvent, test::TestWindowExt};
    use patina_activity_model::views::preferences::MainSection;
    use patina_desktop_protocol::{FromWindow, Reply, WindowRequest};

    cx.update(gpui_kit::init);
    for section in ["dashboard.title", "history.title"] {
        let (client, requests) = Client::test_connection();
        let mut navigation = client.navigation.get();
        navigation.section = MainSection::About;
        client.navigation.set(navigation);
        let (window, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
        cx.run_until_parked();
        for message in requests.try_iter() {
            if let FromWindow::Request(id, req) = message
                && matches!(*req, WindowRequest::Update(_))
            {
                client.test_answer(id, Reply::Update(patina_updater::Snapshot::idle("1.0.0")));
            }
        }
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.hover(section, cx);
            let position = win.find(section).bounds().center();
            win.dispatch_event(
                MouseDownEvent {
                    position,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            let batch: Vec<_> = requests
                .try_iter()
                .filter_map(|message| match message {
                    FromWindow::Request(_, req) => Some(*req),
                    _ => None,
                })
                .collect();
            if section == "dashboard.title" {
                assert!(matches!(batch.as_slice(), [WindowRequest::Today]));
            } else {
                assert!(matches!(
                    batch.as_slice(),
                    [
                        WindowRequest::HistoryModes(None),
                        WindowRequest::HistoryZoom(None),
                        WindowRequest::History {
                            app: None,
                            titles: false,
                            web: false,
                            ..
                        }
                    ]
                ));
            }
            win.remove_window();
        })
        .unwrap();
    }
}
