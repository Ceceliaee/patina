use crate::domain::window_titles::{title_prefixes, TitleNames};
use crate::platform::title_aliases::LocalTitleAliases;
use std::collections::HashSet;

#[derive(Debug)]
pub struct AppTitlePolicy {
    pub capture: bool,
    pub blocked: Option<BlockedTitles>,
}

#[derive(Debug)]
pub struct BlockedTitles {
    pub titles: HashSet<String>,
    pub custom_name: Option<String>,
}

impl AppTitlePolicy {
    pub(super) fn permits(
        &self,
        exe: &str,
        raw: &str,
        recorded_name: Option<&str>,
        aliases: &LocalTitleAliases,
    ) -> bool {
        if !self.capture {
            return false;
        }
        let Some(blocked) = &self.blocked else {
            return true;
        };
        if !title_prefixes(raw).any(|prefix| blocked.titles.contains(prefix)) {
            return true;
        }
        let (Some(recorded_name), Some(local)) = (recorded_name, aliases.available_for_capture())
        else {
            // A candidate can match through the pending session name or a local alias.
            return false;
        };
        let local = local.get(&crate::domain::classification::canonical_exe(exe).to_lowercase());
        let names = TitleNames::with_aliases(
            exe,
            recorded_name,
            blocked.custom_name.as_deref(),
            local.map(Vec::as_slice).unwrap_or_default(),
        );
        names
            .visible(raw)
            .is_none_or(|title| !blocked.titles.contains(title))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pending_session_name_can_only_suppress_possible_title_matches() {
        let policy = AppTitlePolicy {
            capture: true,
            blocked: Some(BlockedTitles {
                titles: HashSet::from(["Private".into()]),
                custom_name: None,
            }),
        };
        let aliases = LocalTitleAliases::default();
        let permits = |raw, name| policy.permits("host.exe", raw, name, &aliases);
        assert!(permits("Other - Workspace", None));
        assert!(!permits("Private - Workspace", None));
        assert!(!permits("Private - Workspace", Some("Workspace")));
        assert!(permits("Private - Workspace", Some("")));
        assert!(permits("Private - Workspace", Some("Editor")));
        assert!(permits("private - Workspace", Some("Workspace")));
    }
}
