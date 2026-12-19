//! Published snapshots supply discovery hints and an irreversible withdrawal
//! floor. Permission prompts and executable code still require a signed ZIP.
use patina_plugin_host::{Manifest, Package, official_slug};
use patina_updater::Transport;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fs::File, io::Read, path::Path};
use tempfile::NamedTempFile;

const INDEX_LIMIT: u64 = 128 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Index {
    schema: u8,
    pub revision: u64,
    pub plugins: Vec<Release>,
    withdrawn: Vec<Withdrawal>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Withdrawal {
    id: String,
    through: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Release {
    pub id: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub requires_service: bool,
    pub version: String,
    pub name: String,
    pub api: u8,
    pub sha256: String,
}

pub(super) struct Offer {
    pub file: NamedTempFile,
    pub manifest: Manifest,
    pub digest: String,
}

impl Index {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > INDEX_LIMIT as usize {
            return Err("Plugin catalog exceeds 128 KiB".into());
        }
        let index: Self = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        if index.schema != 2
            || index.revision == 0
            || index.plugins.len() > 256
            || index.withdrawn.len() > 256
        {
            return Err("Unsupported plugin catalog".into());
        }
        let mut ids = BTreeSet::new();
        for removal in &index.withdrawn {
            if official_slug(&removal.id).is_none() || !ids.insert(&removal.id) {
                return Err("Invalid or duplicate plugin withdrawal".into());
            }
            stable(&removal.through)?;
        }
        ids.clear();
        for entry in &index.plugins {
            if official_slug(&entry.id).is_none()
                || !ids.insert(&entry.id)
                || entry.api == 0
                || entry.sha256.len() != 64
                || !entry.sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                || index.withdraws(&entry.id, &entry.version)
                || entry.name.len() > 100
                || entry.name.trim().is_empty()
                || entry.name.chars().any(|c| {
                    c.is_control() || matches!(c, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                })
            {
                return Err("Invalid or duplicate plugin catalog entry".into());
            }
            stable(&entry.version)?;
        }
        Ok(index)
    }

    pub fn withdraws(&self, id: &str, version: &str) -> bool {
        self.withdrawn
            .iter()
            .any(|w| w.id == id && eligible(&w.through, Some(version), false))
    }

    // Validate the complete publication history, including entries this
    // desktop cannot yet execute. A repair must advance the stable version.
    fn follows(&self, old: &Self) -> bool {
        if self.revision <= old.revision {
            return self == old;
        }
        old.withdrawn
            .iter()
            .all(|w| self.withdraws(&w.id, &w.through))
            && old.plugins.iter().all(|prior| {
                self.withdraws(&prior.id, &prior.version)
                    || self.plugins.iter().any(|current| {
                        current.id == prior.id
                            && (current == prior
                                || eligible(&current.version, Some(&prior.version), true))
                    })
            })
    }

    pub fn compatible(&self) -> impl Iterator<Item = &Release> {
        self.plugins
            .iter()
            .filter(|entry| patina_plugin_host::supports_plugin_api(entry.api.into()))
    }

    fn load(path: &Path) -> Result<Option<Self>, String> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        let mut bytes = Vec::new();
        file.take(INDEX_LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        Self::parse(&bytes).map(Some)
    }

    /// The recovery snapshot is written first. A failed second write must
    /// never make a previously withdrawn release installable after restart.
    /// Mark incomplete pairs for repair on the next successful online check.
    pub fn recover(path: &Path, recovery: &Path) -> Result<(Option<Self>, bool), String> {
        match (Self::load(path), Self::load(recovery)) {
            (Ok(None), Ok(None)) => Ok((None, false)),
            (Ok(Some(main)), Ok(Some(other))) => {
                if main == other {
                    Ok((Some(main), false))
                } else if main.follows(&other) {
                    Ok((Some(main), true))
                } else if other.follows(&main) {
                    Ok((Some(other), true))
                } else {
                    Err("Conflicting saved plugin catalogs".into())
                }
            }
            (Ok(Some(index)), _) | (_, Ok(Some(index))) => Ok((Some(index), true)),
            (Err(error), _) | (_, Err(error)) => Err(error),
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let mut tmp = NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
        serde_json::to_writer(tmp.as_file_mut(), self)?;
        tmp.as_file().sync_all()?;
        tmp.persist(path)?;
        Ok(())
    }

    pub fn fetch(http: &dyn Transport, previous: Option<&Self>) -> Result<Self, String> {
        // A cached snapshot supports browsing but cannot authorize a download.
        let base = r2_base();
        let mut bytes = Vec::new();
        http.get(
            &format!("{base}/plugins/catalog.json"),
            INDEX_LIMIT,
            &mut bytes,
            &mut |_| {},
        )?;
        let next = Self::parse(&bytes)?;
        if previous.is_some_and(|old| !next.follows(old)) {
            return Err("Plugin catalog conflicts with the last accepted revision".into());
        }
        Ok(next)
    }
}

fn stable(version: &str) -> Result<Version, String> {
    let parsed = Version::parse(version).map_err(|e| e.to_string())?;
    if version.len() > 40 || !parsed.pre.is_empty() || !parsed.build.is_empty() {
        return Err("Expected a stable official plugin version".into());
    }
    Ok(parsed)
}

pub(super) fn eligible(version: &str, floor: Option<&str>, installed: bool) -> bool {
    let Ok(version) = stable(version) else {
        return false;
    };
    match floor {
        Some(floor) => Version::parse(floor).is_ok_and(|floor| {
            let order = version.cmp_precedence(&floor);
            order.is_gt() || (!installed && order.is_eq())
        }),
        None => !installed,
    }
}

// Compile the same origin that the release job reads from its pinned main commit.
// Desktop updater endpoints and remote catalog entries cannot select a host.
pub(super) fn r2_base() -> &'static str {
    include_str!("../../../../plugins/origin.txt").trim_end()
}

impl Release {
    pub fn matches(&self, offer: &Offer) -> bool {
        let manifest = &offer.manifest;
        self.id == manifest.id
            && self.requires_service == manifest.requires_service
            && self.name == manifest.name
            && self.version == manifest.version
            && u32::from(self.api) == manifest.api
            && self.sha256 == offer.digest
    }

    pub fn download(&self, http: &dyn Transport) -> Result<Offer, String> {
        let slug = official_slug(&self.id).ok_or("Invalid plugin ID")?;
        let version = stable(&self.version)?;
        let base = r2_base();
        let url = format!("{base}/plugins/{slug}/{version}/{}.zip", self.id);
        let mut file = NamedTempFile::new().map_err(|e| e.to_string())?;
        http.get(&url, 8 * 1024 * 1024, file.as_file_mut(), &mut |_| {})?;
        let offer = Offer::read(file)?;
        if !self.matches(&offer) {
            return Err("Signed plugin differs from catalog entry".to_owned());
        }
        Ok(offer)
    }
}

impl Offer {
    fn read(file: NamedTempFile) -> Result<Self, String> {
        let (package, digest) = Package::read_verified(file.path())?;
        #[cfg(not(test))]
        let publisher = patina_plugin_host::OFFICIAL_PUBLISHER;
        #[cfg(test)]
        let publisher = patina_plugin_host::test_fixtures::publisher();
        if package.publisher != publisher || official_slug(&package.manifest.id).is_none() {
            return Err("Unexpected official plugin publisher or ID".into());
        }
        Ok(Self {
            file,
            manifest: package.display_manifest(),
            digest,
        })
    }

    pub fn allowed(&self, index: Option<&Index>) -> bool {
        index.is_some_and(|i| i.compatible().any(|entry| entry.matches(self)))
    }
}
