use serde::{Deserialize, Serialize};
use std::hash::{DefaultHasher, Hash, Hasher};

/// Names known to belong to the original process, independent of its statistical owner.
pub struct TitleNames(Vec<String>);

fn folded(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_whitespace() && *c != '_')
        .flat_map(char::to_lowercase)
        .collect()
}

fn version(text: &str) -> bool {
    let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
    text.contains('.')
        && text
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

fn split_last_part(title: &str) -> Option<(&str, &str)> {
    let (i, sep) = title.char_indices().rev().find(|&(i, c)| match c {
        '|' | '｜' | '—' | '–' => true,
        '-' => {
            title[..i].ends_with(char::is_whitespace)
                && title[i + 1..].starts_with(char::is_whitespace)
        }
        _ => false,
    })?;
    Some((title[..i].trim_end(), title[i + sep.len_utf8()..].trim()))
}

/// Only these complete prefixes can be produced by removing trailing application names.
pub fn title_prefixes(raw: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(raw.trim()), |title| {
        split_last_part(title).map(|(head, _)| head)
    })
}

impl TitleNames {
    pub fn new(exe: &str, recorded: &str, custom: Option<&str>) -> Self {
        Self::with_aliases(exe, recorded, custom, &[])
    }

    pub fn with_aliases(
        exe: &str,
        recorded: &str,
        custom: Option<&str>,
        local_names: &[String],
    ) -> Self {
        let file = exe.rsplit(['/', '\\']).next().unwrap_or(exe);
        let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
        let mut names: Vec<_> = [recorded, stem, custom.unwrap_or_default()]
            .into_iter()
            .chain(local_names.iter().map(String::as_str))
            .map(folded)
            .filter(|s| !s.is_empty())
            .collect();
        names.sort();
        names.dedup();
        Self(names)
    }
    fn identifies(&self, part: &str) -> bool {
        let matches = |part: &str| self.0.contains(&folded(part));
        matches(part)
            || part
                .rsplit_once(char::is_whitespace)
                .is_some_and(|(name, suffix)| version(suffix) && matches(name))
    }
    pub fn visible<'a>(&self, title: &'a str) -> Option<&'a str> {
        let mut title = title.trim();
        while !title.is_empty() {
            if self.identifies(title) {
                return None;
            }
            let Some((head, tail)) = split_last_part(title) else {
                break;
            };
            if !self.identifies(tail) {
                break;
            }
            title = head;
        }
        (!title.is_empty()).then_some(title)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleRun {
    pub start: i64,
    pub end: i64,
    pub title: String,
    pub url: Option<String>,
    pub duration: i64,
}

#[derive(Default)]
pub struct GroupTitles {
    active: Vec<(i64, i64)>,
    titles: Vec<TitleRun>,
}

impl GroupTitles {
    /// Add every foreground span in chronological order, including untitled activity.
    pub fn record_activity(&mut self, start: i64, end: i64) {
        match self.active.last_mut() {
            Some(span) if start <= span.1 => span.1 = span.1.max(end),
            _ => self.active.push((start, end)),
        }
    }

    pub fn record_title(&mut self, start: i64, end: i64, title: &str, url: Option<&str>) {
        self.titles.push(TitleRun {
            start,
            end,
            title: title.to_owned(),
            url: url.map(str::to_owned),
            duration: end - start,
        });
    }

    pub fn into_runs(mut self) -> Vec<TitleRun> {
        self.titles.sort_by_key(|t| (t.start, t.end));
        self.titles.dedup_by(|next, prev| {
            if prev.title == next.title
                && prev.url == next.url
                && (prev.end >= next.start
                    || self
                        .active
                        .get(self.active.partition_point(|span| span.1 <= prev.end))
                        .is_none_or(|span| span.0 >= next.start))
            {
                prev.end = prev.end.max(next.end);
                prev.duration += next.duration;
                true
            } else {
                false
            }
        });
        self.titles
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TitleInterval {
    pub start: i64,
    pub end: i64,
    pub source: String,
    pub duration: i64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockedTitle {
    pub app: String,
    pub name: String,
    pub title: String,
    /// None until history has been checked. Only a complete search can return Some(false).
    pub has_records: Option<bool>,
    pub captures_titles: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TitleRuleEdit {
    Block { clear_history: bool },
    Unblock,
    ClearHistory,
    ClearHistoryAndDisableAppTitles,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TitleUsage {
    pub app: String,
    pub name: String,
    pub title: String,
    pub duration: i64,
    pub interval_count: usize,
    #[serde(default)]
    pub intervals_hash: Option<u64>,
}

fn interval_hash(source: &str, start: i64, end: i64, duration: i64) -> u64 {
    let mut hash = DefaultHasher::new();
    (source, start, end, duration).hash(&mut hash);
    hash.finish()
}

impl TitleUsage {
    pub fn record_interval(&mut self, source: &str, start: i64, end: i64, duration: i64) {
        self.duration += duration;
        self.interval_count += 1;
        // The ranking visits by day and source; the detail list arrives newest first.
        let hash = self.intervals_hash.get_or_insert(0);
        *hash = hash.wrapping_add(interval_hash(source, start, end, duration));
    }

    pub fn matches_intervals(&self, spans: &[TitleInterval]) -> bool {
        spans.len() == self.interval_count
            && spans.iter().map(|s| s.duration).sum::<i64>() == self.duration
            && self.intervals_hash.is_none_or(|expected| {
                expected
                    == spans.iter().fold(0u64, |hash, s| {
                        hash.wrapping_add(interval_hash(&s.source, s.start, s.end, s.duration))
                    })
            })
    }
}
#[derive(Debug, Serialize, Deserialize)]
pub struct TitleReport {
    pub last_sample: Option<i64>,
    pub rows: Vec<TitleUsage>,
    pub capture: std::collections::BTreeMap<String, bool>,
    pub titles_enabled: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_titles_do_not_span_intervening_foreground_activity() {
        for pattern in 0..3usize.pow(4) {
            let cells: [_; 4] =
                std::array::from_fn(|slot| ["", "A", "B"][pattern / 3usize.pow(slot as u32) % 3]);
            let mut expected = Vec::new();
            let mut start = 0usize;
            while start < cells.len() {
                let title = cells[start];
                let length = cells[start..]
                    .iter()
                    .take_while(|&&cell| cell == title)
                    .count();
                if !title.is_empty() {
                    expected.push((
                        title.to_owned(),
                        start as i64,
                        (start + length) as i64,
                        length as i64,
                    ));
                }
                start += length;
            }
            let mut group = GroupTitles::default();
            group.record_activity(0, cells.len() as i64);
            for (slot, title) in cells.iter().enumerate().rev() {
                if !title.is_empty() {
                    group.record_title(slot as i64, slot as i64 + 1, title, None);
                }
            }
            let observed = group
                .into_runs()
                .into_iter()
                .map(|r| (r.title, r.start, r.end, r.duration))
                .collect::<Vec<_>>();
            assert_eq!(observed, expected, "{cells:?}");
        }
    }

    #[test]
    fn only_complete_source_names_are_removed() {
        for (exe, name, custom, raw, want) in [
            ("Weixin.exe", "Weixin", "微信", "微信", None),
            ("Weixin.exe", "Weixin", "微信", "Weixin", None),
            ("assistant.exe", "ChatGPT", "Codex", "ChatGPT", None),
            ("assistant.exe", "ChatGPT", "Codex", "Codex", None),
            (
                "assistant.exe",
                "ChatGPT",
                "Codex",
                "方案讨论 - ChatGPT",
                Some("方案讨论"),
            ),
            (
                "snow_shot.exe",
                "Snow Shot screenshot utility",
                "",
                "SnowShot - Snow Shot",
                None,
            ),
            (
                "snow_shot.exe",
                "Snow Shot screenshot utility",
                "",
                "截图设置 - Snow Shot",
                Some("截图设置"),
            ),
            (
                "obsidian.exe",
                "Obsidian",
                "",
                "设置 - Obsidian Vault - Obsidian 1.12.7",
                Some("设置 - Obsidian Vault"),
            ),
            (
                "EXCEL.EXE",
                "Microsoft Excel",
                "",
                "项目-A_v2.1.xlsx — Excel",
                Some("项目-A_v2.1.xlsx"),
            ),
            (
                "EXCEL.EXE",
                "Microsoft Excel",
                "",
                "如何使用 Excel",
                Some("如何使用 Excel"),
            ),
            ("Steam.exe", "Steam", "", "启动中...", Some("启动中...")),
            (
                "bilibili.exe",
                "Bilibili",
                "",
                "哔哩哔哩 干杯~-bilibili",
                Some("哔哩哔哩 干杯~-bilibili"),
            ),
            ("QQ.exe", "QQ", "", "QQ", None),
            (
                "QQ.exe",
                "QQ",
                "",
                "示例发布频道 | 腾讯频道",
                Some("示例发布频道 | 腾讯频道"),
            ),
            (
                "game_1.12.game",
                "Game",
                "",
                "说明 | game_1.12",
                Some("说明"),
            ),
            (
                "winword.exe",
                "Microsoft Word",
                "",
                "文档 - Word",
                Some("文档 - Word"),
            ),
        ] {
            let names = TitleNames::new(exe, name, Some(custom));
            assert_eq!(names.visible(raw), want);
            assert_eq!(want.and_then(|s| names.visible(s)), want);
        }
    }
}
