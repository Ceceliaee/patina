use super::*;
use chrono::{DateTime, Local, NaiveDate};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{io::Read, time::Duration};

const FILE: &str = "daily-check.json";
const MINUTE: Duration = Duration::from_secs(60);

#[derive(Default, Serialize, Deserialize)]
pub(super) struct History {
    successful_day: Option<NaiveDate>,
    manifest: Option<String>,
    #[serde(default)]
    confirm_version: Option<String>,
    #[serde(default)]
    retired: Option<(NaiveDate, String)>,
    attempt_day: Option<NaiveDate>,
    attempts: u8,
    retry_at: i64,
}

impl History {
    pub(super) fn load(
        root: &Path,
        config: &Config,
        target: Target,
        snapshot: &mut Snapshot,
    ) -> Self {
        let cached = (|| {
            let input = File::open(root.join(FILE)).ok()?;
            let limit = manifest::MAX_MANIFEST * 3;
            if input.metadata().ok()?.len() > limit {
                return None;
            }
            serde_json::from_reader::<_, Self>(input.take(limit)).ok()
        })();
        let Some(mut history) = cached else {
            return Self::default();
        };
        if let Some(held) = history.confirm_version.as_deref()
            && let (Ok(installed), Ok(held)) = (
                Version::parse(&snapshot.installed_version),
                Version::parse(held),
            )
            && installed >= held
        {
            history.confirm_version = None;
            history.retired = None;
        }
        if let Some(bytes) = &history.manifest {
            let Ok(release) = manifest::parse(
                bytes.as_bytes(),
                config,
                &snapshot.installed_version,
                target,
            ) else {
                return Self::default();
            };
            snapshot.phase = if release.is_some() {
                Phase::Available
            } else {
                Phase::Current
            };
            snapshot.confirmation_required = release.is_some() && history.confirm_version.is_some();
            snapshot.release = release;
        } else if history.successful_day.is_some() {
            return Self::default();
        }
        history
    }

    pub(super) fn save(&self, root: &Path) {
        let write = || -> std::io::Result<()> {
            let mut file = tempfile::NamedTempFile::new_in(root)?;
            serde_json::to_writer(file.as_file_mut(), self)?;
            file.persist(root.join(FILE))?;
            Ok(())
        };
        if let Err(error) = write() {
            eprintln!("save daily update check: {error}");
        }
    }

    pub(super) fn retire_offer(&mut self, url: String) {
        self.manifest = None;
        self.successful_day = None;
        self.confirm_version = None;
        // An unsuccessful replacement lookup must not restart the daily loop.
        self.retired = Some((Local::now().date_naive(), url));
    }

    pub(super) fn retired_url(&self, day: NaiveDate) -> Option<&str> {
        self.retired
            .as_ref()
            .filter(|(retired, _)| *retired == day)
            .map(|(_, url)| url.as_str())
    }

    pub(super) fn success(&mut self, manifest: String, offer: Option<&Release>) -> bool {
        self.successful_day = Some(Local::now().date_naive());
        self.manifest = Some(manifest);
        // A lagging mirror can temporarily report Current or an older release.
        // Neither supersedes an offer awaiting confirmation.
        let Some(offer) = offer else { return false };
        if let Some(held) = self.confirm_version.as_deref() {
            if let (Ok(new), Ok(held)) = (Version::parse(&offer.version), Version::parse(held))
                && new > held
            {
                self.confirm_version = None;
                self.retired = None;
            }
        } else if self.retired.is_some() {
            self.confirm_version = Some(offer.version.clone());
        }
        self.confirm_version.is_some()
    }

    fn wait(&self, now: DateTime<Local>, phase: Phase) -> Duration {
        let day = now.date_naive();
        let midnight = day
            .succ_opt()
            .and_then(|next| next.and_hms_opt(0, 0, 0))
            .and_then(|next| next.and_local_timezone(Local).earliest())
            .and_then(|next| (next - now).to_std().ok())
            .unwrap_or(MINUTE);
        if self.successful_day == Some(day)
            || self.retired_url(day).is_some()
            || matches!(phase, Phase::Ready | Phase::Installing | Phase::Downloading)
            || (self.attempt_day == Some(day) && self.attempts >= 3)
        {
            return midnight;
        }
        if phase == Phase::Checking {
            return MINUTE.min(midnight);
        }
        if self.attempt_day == Some(day) && self.retry_at > now.timestamp() {
            return Duration::from_secs((self.retry_at - now.timestamp()) as u64).min(midnight);
        }
        Duration::ZERO
    }

    fn attempt(&mut self, now: DateTime<Local>) {
        let day = now.date_naive();
        if self.attempt_day != Some(day) {
            self.attempt_day = Some(day);
            self.attempts = 0;
        }
        self.attempts += 1;
        self.set_retry_time(now);
    }
    pub(super) fn failed(&mut self, root: &Path) {
        self.set_retry_time(Local::now());
        self.save(root);
    }
    fn set_retry_time(&mut self, now: DateTime<Local>) {
        self.retry_at = now.timestamp() + if self.attempts == 1 { 60 } else { 900 };
    }
}

impl Service {
    pub fn check_when_due(&self) -> Duration {
        self.check_at(Local::now())
    }
    fn check_at(&self, now: DateTime<Local>) -> Duration {
        let mut state = self.inner.lock().unwrap();
        if state.shutting_down {
            return Duration::MAX;
        }
        let wait = state.history.wait(now, state.snapshot.phase);
        if !wait.is_zero() {
            return wait;
        }
        if state.manual_check
            && state.snapshot.can_update_automatically()
            && state.snapshot.phase == Phase::Available
        {
            return MINUTE;
        }
        state.history.attempt(now);
        state.history.save(&self.root);
        let previous = state.snapshot.phase;
        state.manual_check = false;
        state.snapshot.phase = Phase::Checking;
        drop(state);
        self.start_worker(Request::Check, Some(previous));
        MINUTE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Days, TimeZone};

    #[cfg(debug_assertions)]
    #[test]
    fn an_offline_rollover_keeps_the_offer_and_a_ready_package_is_never_rechecked() {
        let dir = tempfile::tempdir().unwrap();
        let feed = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/feed");
        for file in ["config.json", "manifest.json", "payload.bin"] {
            fs::copy(feed.join(file), dir.path().join(file)).unwrap();
        }
        let service = crate::fixture::service(dir.path().join("updates"), dir.path()).unwrap();
        service.check_when_due();
        assert_eq!(crate::tests::settled(&service).phase, Phase::Available);
        fs::remove_file(dir.path().join("manifest.json")).unwrap();
        let tomorrow = Local::now() + Days::new(1);
        service.check_at(tomorrow);
        let offer = crate::tests::settled(&service);
        assert_eq!(offer.phase, Phase::Available);
        assert_eq!(offer.release.unwrap().version, "0.2.0");
        assert!(offer.error.is_none());
        service.request(Request::Download).unwrap();
        assert_eq!(crate::tests::settled(&service).phase, Phase::Ready);
        service.check_at(tomorrow + Days::new(1));
        assert_eq!(service.snapshot().phase, Phase::Ready);
        assert!(
            service
                .inner
                .lock()
                .unwrap()
                .ready
                .as_ref()
                .unwrap()
                .installer
                .is_file()
        );
    }

    #[test]
    fn a_recovered_version_waits_for_confirmation_until_superseded() {
        let mut history = History::default();
        let mut offer = Release {
            version: "1.0.0".into(),
            notes: String::new(),
            target: Target::X64,
            url: "https://fixture.invalid/a".into(),
            signature: String::new(),
            size: 10,
        };
        assert!(!history.success("A".into(), Some(&offer)));
        history.retire_offer(offer.url.clone());
        let today = Local::now().date_naive();
        assert_eq!(history.retired_url(today), Some(offer.url.as_str()));
        assert!(history.retired_url(today.succ_opt().unwrap()).is_none());
        assert!(!history.success("current".into(), None));
        offer.version = "1.1.0".into();
        offer.url = "https://fixture.invalid/b".into();
        assert!(history.success("B".into(), Some(&offer)));
        assert!(!history.success("current".into(), None));
        offer.version = "1.0.0".into();
        assert!(history.success("old mirror".into(), Some(&offer)));
        offer.version = "1.1.0".into();
        assert!(history.success("B".into(), Some(&offer)));
        offer.version = "1.2.0".into();
        assert!(!history.success("C".into(), Some(&offer)));
    }

    #[test]
    fn retries_are_bounded_and_waking_on_a_later_date_starts_a_new_budget() {
        let now = Local
            .with_ymd_and_hms(2026, 4, 8, 10, 0, 0)
            .earliest()
            .unwrap();
        let mut history = History::default();
        let mut at = now;
        for delay in [60, 900] {
            assert!(history.wait(at, Phase::Idle).is_zero());
            history.attempt(at);
            assert_eq!(history.wait(at, Phase::Idle), Duration::from_secs(delay));
            at += chrono::Duration::seconds(delay as i64);
        }
        history.attempt(at);
        assert!(history.wait(at + chrono::Duration::hours(2), Phase::Idle) > MINUTE);
        let wake = now + Days::new(3);
        assert!(history.wait(wake, Phase::Idle).is_zero());
        history.attempt(wake);
        assert_eq!(history.attempts, 1);
        history.successful_day = Some(wake.date_naive());
        assert!(history.wait(wake, Phase::Available) > MINUTE);
        let tomorrow = wake + Days::new(1);
        assert!(history.wait(tomorrow, Phase::Available).is_zero());
        for phase in [
            Phase::Checking,
            Phase::Downloading,
            Phase::Ready,
            Phase::Installing,
        ] {
            assert!(!history.wait(tomorrow, phase).is_zero());
        }
    }
}
