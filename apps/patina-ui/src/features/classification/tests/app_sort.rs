use super::*;
use gpui_kit::{AnyWindowHandle, Role};
use patina_activity_model::{ClassificationUsage, views::preferences::ClassificationSort};

const ALPHA: &str = "app:z.exe";
const BETA: &str = "app:a.exe";
const GAMMA: &str = "app:m.exe";

fn catalog() -> Reply {
    let Reply::Rules(mut data) = rules(false) else {
        unreachable!()
    };
    data.websites = WebsiteRuleDraft {
        domains: ["z.com", "sub.z.com", "off.z.com", "a.com", "m.com"]
            .map(str::to_owned)
            .into(),
        ..Default::default()
    };
    data.websites.set_member("off.z.com", false, false);
    for mut site in data.websites.cards() {
        site.name = match site.domain.as_str() {
            "z.com" => "Alpha",
            "a.com" => "Beta",
            _ => "Gamma",
        }
        .into();
        data.websites.assign(&site);
    }
    data.categories.push(("dev".into(), "Development".into()));
    let sample = data.apps.pop().unwrap();
    data.apps = [
        ("z.exe", "Alpha", "dev"),
        ("a.exe", "Beta", "dev"),
        ("m.exe", "Gamma", "other"),
    ]
    .map(|(exe, name, category)| AppRule {
        exe: exe.into(),
        name: name.into(),
        original_name: Some(name.into()),
        category: category.into(),
        ..sample.clone()
    })
    .into();
    Reply::Rules(data)
}

fn serve_catalog(
    cx: &mut TestAppContext,
    client: &Client,
    requests: &Receiver<FromWindow>,
) -> usize {
    let mut usage_reads = 0;
    loop {
        cx.run_until_parked();
        let Some(message) = requests.try_iter().next() else {
            return usage_reads;
        };
        if let FromWindow::Request(id, query) = message {
            let answer = match *query {
                WindowRequest::Rules => catalog(),
                WindowRequest::Icons(_) => Reply::Icons(vec![]),
                WindowRequest::ClassificationMode(_) => Reply::Done,
                request @ (WindowRequest::ClassificationAppUsage
                | WindowRequest::ClassificationWebUsage(_)) => {
                    usage_reads += 1;
                    let keys = if let WindowRequest::ClassificationWebUsage(owners) = request {
                        assert_eq!(owners.len(), 4);
                        assert_eq!(owners["sub.z.com"], owners["z.com"]);
                        assert!(!owners.contains_key("off.z.com"));
                        ["z.com", "a.com", "m.com"].map(|domain| owners[domain].clone())
                    } else {
                        ["z.exe", "a.exe", "m.exe"].map(str::to_owned)
                    };
                    let stats = keys
                        .into_iter()
                        .zip([(20, 3, 300), (10, 7, 100), (30, 8, 200)]);
                    Reply::ClassificationUsage(
                        stats
                            .map(|(key, (last, days, total))| {
                                (
                                    key,
                                    ClassificationUsage {
                                        last_used_ms: Some(last),
                                        active_days_mask: days,
                                        total_ms: total,
                                    },
                                )
                            })
                            .collect(),
                    )
                }
                _ => panic!("unexpected classification request"),
            };
            client.test_answer(id, answer);
        }
    }
}

fn assert_card_order(cx: &mut TestAppContext, window: AnyWindowHandle, expected: &[&str]) {
    assert_order(cx, window, [ALPHA, BETA, GAMMA], expected);
}

fn assert_order(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    keys: [&str; 3],
    expected: &[&str],
) {
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let mut shown: Vec<_> = keys
            .into_iter()
            .filter_map(|key| {
                let bounds = win.try_find(SharedString::from(key.to_owned()))?.bounds();
                Some((bounds.top(), bounds.left(), key))
            })
            .collect();
        shown.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        assert_eq!(shown.iter().map(|row| row.2).collect::<Vec<_>>(), expected);
    })
    .unwrap();
}

fn choose_sort(cx: &mut TestAppContext, window: AnyWindowHandle, option: usize) {
    click_and_settle(cx, window, "app-sort");
    click_and_settle(cx, window, ("option", option));
}

#[gpui_kit::test]
fn adjacent_menus_sort_app_cards_and_filter_categories_independently(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, _) = open_catalog(cx, &client);
    assert_eq!(serve_catalog(cx, &client, &requests), 0);
    assert_card_order(cx, window, &[ALPHA, BETA, GAMMA]);
    cx.update_window(window, |_, win, _| {
        let filter = win.find("category-filter");
        let sort = win.find("app-sort");
        for trigger in [&filter, &sort] {
            assert_eq!(trigger.role(), Some(Role::ComboBox));
            assert!(trigger.path().contains(&"app-search".into()));
        }
        let (filter, sort) = (filter.bounds(), sort.bounds());
        assert_eq!(filter.size, sort.size);
        assert_eq!(filter.top(), sort.top());
        assert!((filter.right() - sort.left()).abs() <= px(1.));
    })
    .unwrap();
    for (index, expected) in [
        [ALPHA, BETA, GAMMA],
        [GAMMA, ALPHA, BETA],
        [BETA, ALPHA, GAMMA],
        [ALPHA, GAMMA, BETA],
        [BETA, GAMMA, ALPHA],
    ]
    .into_iter()
    .enumerate()
    {
        choose_sort(cx, window, index);
        assert_eq!(
            serve_catalog(cx, &client, &requests),
            usize::from(index == 1)
        );
        assert_card_order(cx, window, &expected);
    }

    click_and_settle(cx, window, "category-filter");
    click_and_settle(cx, window, ("option", 1usize)); // Development
    assert_card_order(cx, window, &[BETA, ALPHA]);
    choose_sort(cx, window, 3); // Total usage
    assert_card_order(cx, window, &[ALPHA, BETA]);
    click_and_settle(cx, window, "app-sort");
    cx.update_window(window, |_, win, _| {
        assert_eq!(win.find("app-sort").expanded(), Some(true));
        assert_eq!(win.find(("option", 3usize)).selected(), Some(true));
    })
    .unwrap();
    click_and_settle(cx, window, "category-filter");
    cx.update_window(window, |_, win, cx| {
        assert_eq!(win.find("app-sort").expanded(), Some(false));
        assert_eq!(win.find("category-filter").expanded(), Some(true));
        let row = win.find(("option", 1usize));
        assert_eq!(row.role(), Some(Role::ListBoxOption));
        assert_eq!(row.selected(), Some(true));
        assert!(win.try_find(("option", 3usize)).is_none());
        win.press("home", cx);
        win.render_frame(cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_card_order(cx, window, &[ALPHA, GAMMA, BETA]);

    cx.update_window(window, |_, win, cx| {
        win.within("classification-object-mode")
            .click(("segment", 1usize), cx);
    })
    .unwrap();
    assert_eq!(serve_catalog(cx, &client, &requests), 0);
    click_and_settle(cx, window, "category-filter");
    cx.update_window(window, |_, win, _| {
        assert!(win.try_find("app-sort").is_none());
        assert_eq!(
            win.find(("option", 0usize)).role(),
            Some(Role::ListBoxOption)
        );
        assert!(win.try_find(("option", 3usize)).is_none());
    })
    .unwrap();

    assert_eq!(
        client.navigation.get().classification_app_sort,
        ClassificationSort::TotalUsage
    );
    let (next, _) = open_catalog(cx, &client);
    assert_eq!(serve_catalog(cx, &client, &requests), 1);
    assert_card_order(cx, next, &[ALPHA, GAMMA, BETA]);
}

#[gpui_kit::test]
fn website_menu_sorts_group_cards_and_remembers_each_tab(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, _) = open_catalog(cx, &client);
    assert_eq!(serve_catalog(cx, &client, &requests), 0);
    choose_sort(cx, window, 4);
    let switch = |cx: &mut TestAppContext, index: usize| {
        cx.update_window(window, |_, win, cx| {
            win.within("classification-object-mode")
                .click(("segment", index), cx);
        })
        .unwrap();
        assert_eq!(serve_catalog(cx, &client, &requests), 0);
    };
    switch(cx, 1);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let filter = win.find("category-filter").bounds();
        let sort = win.find("web-sort");
        assert_eq!(sort.role(), Some(Role::ComboBox));
        assert!(sort.path().contains(&"app-search".into()));
        let sort = sort.bounds();
        assert_eq!(filter.size, sort.size);
        assert_eq!(filter.top(), sort.top());
        assert!((filter.right() - sort.left()).abs() <= px(1.));
        assert!(win.try_find("app-sort").is_none());
    })
    .unwrap();
    let keys = ["z.com", "a.com", "m.com"].map(|domain| {
        format!(
            "web:{}",
            patina_activity_model::web_links::group_key(domain)
        )
    });
    let keys = keys.each_ref().map(String::as_str);
    let [a, b, c] = keys;
    assert_order(cx, window, keys, &[a, b, c]);
    for (index, expected) in [
        (4usize, [b, c, a]),
        (1, [c, a, b]),
        (2, [b, a, c]),
        (0, [a, b, c]),
        (3, [a, c, b]),
    ] {
        click_and_settle(cx, window, "web-sort");
        click_and_settle(cx, window, ("option", index));
        assert_eq!(
            serve_catalog(cx, &client, &requests),
            usize::from(index == 1)
        );
        cx.update_window(window, |_, win, _| {
            assert_eq!(win.find("web-sort").expanded(), Some(false));
        })
        .unwrap();
        assert_order(cx, window, keys, &expected);
    }
    switch(cx, 0);
    assert_card_order(cx, window, &[BETA, GAMMA, ALPHA]);
    switch(cx, 1);
    assert_order(cx, window, keys, &[a, c, b]);
    click_and_settle(cx, window, "web-sort");
    cx.update_window(window, |_, win, _| {
        for index in 0..5usize {
            assert_eq!(win.find(("option", index)).selected(), Some(index == 3));
        }
    })
    .unwrap();
    let nav = client.navigation.get();
    assert_eq!(nav.classification_app_sort, ClassificationSort::Identifier);
    assert_eq!(nav.classification_web_sort, ClassificationSort::TotalUsage);
}

#[gpui_kit::test]
fn usage_sort_can_retry_and_a_late_reply_respects_the_new_selection(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, _) = open_catalog(cx, &client);
    assert_eq!(serve_catalog(cx, &client, &requests), 0);
    choose_sort(cx, window, 1);
    let read = request(&requests, |r| {
        matches!(r, WindowRequest::ClassificationAppUsage)
    });
    choose_sort(cx, window, 2);
    client.test_reject(read, RequestError::Busy);
    assert_eq!(serve_catalog(cx, &client, &requests), 0);
    assert_card_order(cx, window, &[ALPHA, BETA, GAMMA]);

    click_and_settle(cx, window, "retry");
    choose_sort(cx, window, 4);
    assert_card_order(cx, window, &[BETA, GAMMA, ALPHA]);
    assert_eq!(serve_catalog(cx, &client, &requests), 1);
    assert_card_order(cx, window, &[BETA, GAMMA, ALPHA]);
    choose_sort(cx, window, 2);
    assert_eq!(serve_catalog(cx, &client, &requests), 0);
    assert_card_order(cx, window, &[BETA, ALPHA, GAMMA]);
}
