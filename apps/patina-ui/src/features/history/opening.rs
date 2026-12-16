use super::*;
use gpui_kit::base::Button;

const DETAIL_WAIT: Duration = Duration::from_millis(100);

pub(crate) struct DetailSource {
    pub client: Rc<Client>,
    pub date: i64,
    pub name: String,
    pub web: bool,
    pub icon: Option<(Arc<Image>, Option<u32>)>,
}

impl DetailSource {
    fn load(self, key: &str, commit: PageCommit, cx: &mut App) -> Entity<History> {
        cx.new(|cx| {
            let mut page = History::unstarted(
                self.client,
                self.date,
                Some((key.to_owned(), self.name)),
                self.web,
                cx,
            )
            .with_target_icon(self.icon);
            page.refresh_after_press(commit, cx);
            page
        })
    }
}

pub(crate) trait DetailHost: Sized + 'static {
    fn detail_load(&mut self) -> &mut DetailLoad;
    fn detail_source(&self, key: &str, cx: &App) -> Option<DetailSource>;
    fn show_detail(
        &mut self,
        key: &str,
        view: Entity<History>,
        win: &mut Window,
        cx: &mut Context<Self>,
    );
    fn select_detail_row(&mut self, _key: &str, _multi: bool, _cx: &mut Context<Self>) {}
}

// Only a confirmed click may show a dialog. Dropping the state cancels the other callbacks.
#[derive(Default)]
pub(crate) enum DetailLoad {
    #[default]
    Idle,
    Pressed {
        key: SharedString,
        read: PressedHistory,
        expiry: Option<Task<()>>,
    },
    Opening {
        key: SharedString,
        view: Entity<History>,
        trigger: Option<FocusHandle>,
        _ready: Subscription,
        _timeout: Task<()>,
    },
}

impl DetailLoad {
    pub(crate) fn opening(&self) -> bool {
        matches!(self, Self::Opening { .. })
    }

    pub(crate) fn cancel(&mut self) {
        *self = Self::Idle;
    }

    fn cancel_for(&mut self, target: &SharedString) {
        if matches!(self, Self::Pressed { key, .. } | Self::Opening { key, .. } if key == target) {
            self.cancel();
        }
    }
}

pub(crate) fn detail_button<T: DetailHost>(
    button: Button,
    key: &str,
    cx: &mut Context<T>,
) -> Button {
    let key = SharedString::from(key.to_owned());
    let press = key.clone();
    let outside = key.clone();
    let release = key.clone();
    let accessible = key.clone();
    let view = cx.weak_entity();
    button
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |host, e: &MouseDownEvent, _, cx| {
                prepare(host, &press, e.click_count, cx);
            }),
        )
        .on_mouse_down_out(
            cx.listener(move |host, _, _, _| host.detail_load().cancel_for(&outside)),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(move |host, _, _, _| host.detail_load().cancel_for(&release)),
        )
        .on_key_down(cx.listener(|host, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" && !matches!(host.detail_load(), DetailLoad::Idle) {
                host.detail_load().cancel();
                cx.stop_propagation();
            }
        }))
        .on_a11y_action(AccessibleAction::Click, move |_, win, cx| {
            let _ = view.update(cx, |host, cx| open(host, &accessible, true, win, cx));
        })
        .on_click(cx.listener(move |host, event: &ClickEvent, win, cx| {
            cx.stop_propagation();
            if event.is_keyboard() || event.click_count() == 2 {
                open(host, &key, event.is_keyboard(), win, cx);
            } else {
                host.select_detail_row(&key, event.modifiers().control, cx);
            }
        }))
}

fn prepare<T: DetailHost>(host: &mut T, key: &SharedString, clicks: usize, cx: &mut Context<T>) {
    if clicks == 2
        && let DetailLoad::Pressed {
            key: pressed,
            expiry,
            ..
        } = host.detail_load()
        && pressed == key
    {
        // A held second press may be released after the system double-click interval.
        *expiry = None;
        return;
    }
    host.detail_load().cancel();
    if clicks != 1 {
        return;
    }
    let Some(source) = host.detail_source(key, cx).filter(|s| !s.web) else {
        return;
    };
    let Some(day) = local_day(source.date) else {
        return;
    };
    let client = source.client.clone();
    let read = PressedHistory::new(&client, day, |commit| source.load(key, commit, cx));
    let expiry = cx
        .background_executor()
        .timer(crate::windows::double_click_interval());
    *host.detail_load() = DetailLoad::Pressed {
        key: key.clone(),
        read,
        expiry: Some(cx.spawn(async move |view, cx| {
            expiry.await;
            let _ = view.update(cx, |host, _| host.detail_load().cancel());
        })),
    };
}

fn open<T: DetailHost>(
    host: &mut T,
    key: &SharedString,
    keyboard: bool,
    win: &mut Window,
    cx: &mut Context<T>,
) {
    let pending = std::mem::take(host.detail_load());
    let Some(source) = host.detail_source(key, cx) else {
        return;
    };
    let immediate = keyboard || source.web;
    let prepared = match pending {
        DetailLoad::Pressed {
            key: pressed, read, ..
        } if !immediate && pressed == *key => local_day(source.date)
            .and_then(|day| read.commit_for_date(&source.client, day, |_| false, cx)),
        _ => None,
    };
    let detail = prepared.unwrap_or_else(|| source.load(key, PageCommit::default(), cx));
    detail.update(cx, |_, cx| History::observe_window(win, cx));
    if immediate || detail.read(cx).ready_to_present() {
        host.show_detail(key, detail, win, cx);
        return;
    }

    // Time out presentation, never the day read. Both paths keep the same detail entity.
    let id = detail.entity_id();
    let budget = cx.background_executor().timer(DETAIL_WAIT);
    let ready = cx.observe_in(&detail, win, move |host, view, win, cx| {
        if view.read(cx).ready_to_present() {
            present(host, id, win, cx);
        }
    });
    let timeout = cx.spawn_in(win, async move |view, cx| {
        budget.await;
        let _ = view.update_in(cx, |host, win, cx| present(host, id, win, cx));
    });
    *host.detail_load() = DetailLoad::Opening {
        key: key.clone(),
        view: detail,
        trigger: win.focused(cx),
        _ready: ready,
        _timeout: timeout,
    };
}

fn present<T: DetailHost>(host: &mut T, id: EntityId, win: &mut Window, cx: &mut Context<T>) {
    if !matches!(host.detail_load(), DetailLoad::Opening {view, ..} if view.entity_id() == id) {
        return;
    }
    let DetailLoad::Opening {
        key, view, trigger, ..
    } = std::mem::take(host.detail_load())
    else {
        return;
    };
    if win.focused(cx) == trigger
        && host.detail_source(&key, cx).is_some_and(|source| {
            !source.web && local_day(source.date) == local_day(view.read(cx).date)
        })
    {
        host.show_detail(&key, view, win, cx);
    }
}
