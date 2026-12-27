//! Desktop source policy shared by script version checks and repository updates.

use crate::{
    NoopOutput, RepositoryKind, UpdateChannel, UpdaterError, UpdaterResult,
    config::UpdaterConfig,
    repo::{
        GitExecutor, RealGitExecutor, SourceProbe, SourceSelector, commit_contains, repository_urls,
    },
};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendSource {
    Auto,
    MirrorChyan,
    Git {
        name: &'static str,
        url: &'static str,
    },
}

impl BackendSource {
    pub fn parse(channel: UpdateChannel, name: &str) -> UpdaterResult<Self> {
        match name.trim() {
            "auto" => Ok(Self::Auto),
            "mirrorc" if channel == UpdateChannel::Stable => Ok(Self::MirrorChyan),
            name => git_sources(channel)
                .find(|source| source.name() == name)
                .ok_or_else(|| {
                    UpdaterError::Config(format!(
                        "Backend source {name:?} is unavailable for {}",
                        channel.as_str()
                    ))
                }),
        }
    }

    /// Older installations used the private CDK implicitly on Stable.
    pub fn configured(config: &UpdaterConfig, channel: UpdateChannel, has_cdk: bool) -> Self {
        if let Some(name) = &config.desktop.backend_update_source {
            return Self::parse(channel, name).unwrap_or(Self::Auto);
        }
        if channel == UpdateChannel::Stable && has_cdk {
            return Self::MirrorChyan;
        }
        git_sources(channel)
            .find(|source| source.name() == config.general.get_remote_sha_method.trim())
            .unwrap_or(Self::Auto)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::MirrorChyan => "mirrorc",
            Self::Git { name, .. } => name,
        }
    }

    pub fn git_url(self) -> Option<&'static str> {
        match self {
            Self::Git { url, .. } => Some(url),
            _ => None,
        }
    }

    /// A known older Git tip will be refused by the checked install, so it
    /// must not trigger a manual prompt or interrupt running schedules.
    pub fn update_available(self, root: &Path, local: Option<&str>, remote: &str) -> bool {
        if local == Some(remote) {
            return false;
        }
        if self.git_url().is_some()
            && let Some(installed) = local.and_then(|sha| git2::Oid::from_str(sha).ok())
            && let Ok(candidate) = git2::Oid::from_str(remote)
            && let Ok(repo) = git2::Repository::open(root)
        {
            return commit_contains(&repo, installed, candidate) != Some(true);
        }
        true
    }

    /// For a checked update, use the exact source that provided the displayed version.
    pub fn checked(self, channel: UpdateChannel, name: &str) -> Option<Self> {
        let source = Self::parse(channel, name).ok()?;
        match (self, source) {
            (Self::Auto, Self::Git { .. }) => Some(source),
            (_, Self::Auto) => None,
            (configured, checked) if configured == checked => Some(checked),
            _ => None,
        }
    }

    /// Resolve Auto through the same persisted ranking the repository updater uses.
    pub fn check_git<F>(
        self,
        channel: UpdateChannel,
        ranking_path: &Path,
        lookup: F,
    ) -> UpdaterResult<(Self, String)>
    where
        F: Fn(&str) -> UpdaterResult<String> + Clone + Send + Sync + 'static,
    {
        if let Self::Git { url, .. } = self {
            return lookup(url).map(|sha| (self, sha));
        }
        if self != Self::Auto {
            return Err(UpdaterError::Config(
                "The selected source does not use Git".into(),
            ));
        }

        let urls = repository_urls(RepositoryKind::Main, channel);
        let pairs = urls
            .iter()
            .map(|url| (url.clone(), url.clone()))
            .collect::<Vec<_>>();
        let probe = HeadProbe {
            lookup,
            versions: Arc::default(),
        };
        let mut selector = SourceSelector::load(Some(ranking_path), &urls)?;
        let mut last_error = None;
        loop {
            let url = selector
                .next_source(&pairs, &probe, &NoopOutput, "main repository")
                .map_err(|error| last_error.take().unwrap_or(error))?;
            let source = git_sources(channel)
                .find(|source| source.git_url() == Some(url.as_str()))
                .ok_or_else(|| UpdaterError::Config(format!("Unknown backend Git source {url}")))?;
            let probed = probe.versions.lock().unwrap().remove(&url);
            match probed.map(Ok).unwrap_or_else(|| (probe.lookup)(&url)) {
                Ok(sha) => {
                    selector.mark_succeeded(&url)?;
                    return Ok((source, sha));
                }
                Err(error) => {
                    selector.mark_failed(&url)?;
                    last_error = Some(error);
                }
            }
        }
    }
}

pub fn installed_version(root: &Path, recorded: &str) -> Option<String> {
    if !root.as_os_str().is_empty()
        && root.join(".git").exists()
        && let Ok(sha) = RealGitExecutor
            .local_sha_git2(root)
            .or_else(|_| RealGitExecutor.local_sha_cli(root))
    {
        return Some(sha);
    }
    let version = recorded.trim();
    (!version.is_empty()).then(|| version.to_owned())
}

/// Maps the configured repository URLs to the identifiers exposed by Settings.
pub fn git_sources(channel: UpdateChannel) -> impl Iterator<Item = BackendSource> {
    use crate::constants::{MAIN_REPO_SRC, MAIN_REPO_SRC_DEV};
    let sources = match channel {
        UpdateChannel::Stable => &MAIN_REPO_SRC,
        UpdateChannel::Dev => &MAIN_REPO_SRC_DEV,
    };
    std::iter::once(sources.main)
        .chain(sources.proxy.iter().copied())
        .filter_map(|url| {
            let name = match url.strip_prefix("https://")?.split('/').next()? {
                "github.com" => "github",
                "cnb.cool" => "cnb",
                "gitee.com" => "gitee",
                "gitcode.com" => "gitcode",
                "v4.gh-proxy.org" => "github_proxy_v4",
                "v6.gh-proxy.org" => "github_proxy_v6",
                "cdn.gh-proxy.org" => "github_proxy_cdn",
                "gh-proxy.org" => "gh_proxy",
                "gh.sevencdn.com" => "sevencdn",
                "githubfast.com" => "githubfast",
                _ => return None,
            };
            Some(BackendSource::Git { name, url })
        })
}

#[derive(Clone)]
struct HeadProbe<F> {
    lookup: F,
    versions: Arc<Mutex<HashMap<String, String>>>,
}

impl<F: Fn(&str) -> UpdaterResult<String> + Send + Sync> SourceProbe for HeadProbe<F> {
    fn measure(&self, url: &str) -> UpdaterResult<Duration> {
        let start = Instant::now();
        let sha = (self.lookup)(url)?;
        self.versions.lock().unwrap().insert(url.to_string(), sha);
        Ok(start.elapsed())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STABLE: UpdateChannel = UpdateChannel::Stable;

    #[test]
    fn desktop_preserves_legacy_mirror_users_and_respects_explicit_git_selection() {
        let mut config = UpdaterConfig::default();
        assert_eq!(
            BackendSource::configured(&config, STABLE, false),
            BackendSource::Auto
        );
        assert_eq!(
            BackendSource::configured(&config, STABLE, true),
            BackendSource::MirrorChyan
        );
        config.desktop.backend_update_source = Some("gitee".into());
        let selected = BackendSource::configured(&config, STABLE, true);
        assert_eq!(selected.name(), "gitee");
        assert_eq!(selected.checked(STABLE, "gitee"), Some(selected));
        assert_eq!(selected.checked(STABLE, "github"), None);
        assert_eq!(selected.checked(STABLE, "mirrorc"), None);
        assert_eq!(BackendSource::MirrorChyan.checked(STABLE, "github"), None);
    }

    #[test]
    fn selected_git_source_has_no_fallback() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("main.json");
        let source = BackendSource::parse(STABLE, "cnb").unwrap();
        let result = source.check_git(STABLE, &path, move |url| {
            assert_eq!(Some(url), source.git_url());
            Err(UpdaterError::Network("selected source is offline".into()))
        });
        assert_eq!(result.unwrap_err().message(), "selected source is offline");
        assert!(!path.exists());
    }

    #[test]
    fn auto_reuses_the_installation_source_and_binds_updates_to_its_version() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("main.json");
        let urls = repository_urls(RepositoryKind::Main, STABLE);
        let mirror = BackendSource::parse(STABLE, "gitee").unwrap();
        let mut selector = SourceSelector::load(Some(&path), &urls).unwrap();
        selector.mark_succeeded(mirror.git_url().unwrap()).unwrap();

        let (selected, sha) = BackendSource::Auto
            .check_git(STABLE, &path, move |url| {
                assert_eq!(Some(url), mirror.git_url());
                Ok("installed-sha".into())
            })
            .unwrap();
        assert_eq!(sha, "installed-sha");
        assert_eq!(selected, mirror);
        assert_eq!(
            BackendSource::Auto.checked(STABLE, selected.name()),
            Some(selected)
        );
        assert_eq!(BackendSource::Auto.checked(STABLE, "mirrorc"), None);
    }
}
