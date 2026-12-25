//! Git repository synchronization and source ranking.

use crate::{
    GitBackend, OutputSink, OutputStyle, RepositoryKind, UpdateChannel, UpdateStatus, UpdaterError,
    UpdaterResult, constants,
};
use baas_term::threader::{ThreadLogStyle, ThreadProgressBar};
use git2::{FetchOptions, RemoteCallbacks, Repository, build::RepoBuilder};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{OnceLock, mpsc},
    thread,
    time::{Duration, Instant},
};

const DEFAULT_BRANCH: &str = "master";
// Fresh checkouts must be readable by GitUpdateGuard even when Git defaults to reftable.
pub(crate) const CLONE_REF_FORMAT: &str = "init.defaultRefFormat=files";

const DELIVERY_REPOSITORY: &str = "baas.deliveryRepository";
const DELIVERY_REF: &str = "baas.deliveryRef";

/// Protects an installed delivery ref before a fetched mirror can replace it.
///
/// Fetch success only proves availability. A mirror may still advertise an old
/// tip, so validation must happen between fetch and reset, including for PTYs.
pub(crate) struct GitUpdateGuard {
    previous: git2::Oid,
    repository: String,
    requested_ref: String,
    protect_head: bool,
    expected_sha: Option<git2::Oid>,
}

impl GitUpdateGuard {
    pub(crate) fn capture(url: &str, requested_ref: &str, target: &Path) -> UpdaterResult<Self> {
        let sources = [
            &constants::MAIN_REPO_SRC,
            &constants::MAIN_REPO_SRC_DEV,
            &constants::CPP_REPO_SRC,
        ];
        let source = sources.into_iter().find(|source| {
            std::iter::once(source.main)
                .chain(source.proxy.iter().copied())
                .any(|candidate| {
                    normalized_repository_url(candidate) == normalized_repository_url(url)
                })
        });
        let canonical = source.map_or(url, |source| source.main);
        let aliases = source
            .map(|source| {
                std::iter::once(source.main)
                    .chain(source.proxy.iter().copied())
                    .collect()
            })
            .unwrap_or_else(|| vec![url]);
        Self::capture_delivery(url, requested_ref, target, canonical, &aliases)
    }

    fn capture_delivery(
        url: &str,
        requested_ref: &str,
        target: &Path,
        canonical: &str,
        aliases: &[&str],
    ) -> UpdaterResult<Self> {
        let repo = Repository::open(target)?;
        let head = repo.head()?;
        let previous = head.peel_to_commit()?.id();
        let repository = normalized_repository_url(canonical);
        let mut config = repo.config()?;
        let installed_repository = config.get_string(DELIVERY_REPOSITORY).ok();
        let installed_ref = config.get_string(DELIVERY_REF).ok();
        let installed = installed_repository.zip(installed_ref).or_else(|| {
            let origin = repo.find_remote("origin").ok()?;
            let origin = normalized_repository_url(origin.url().ok()?);
            let old_repository = [
                &constants::MAIN_REPO_SRC,
                &constants::MAIN_REPO_SRC_DEV,
                &constants::CPP_REPO_SRC,
            ]
            .into_iter()
            .find(|source| {
                std::iter::once(source.main)
                    .chain(source.proxy.iter().copied())
                    .any(|alias| normalized_repository_url(alias) == origin)
            })
            .map(|source| normalized_repository_url(source.main))
            .unwrap_or_else(|| {
                if aliases
                    .iter()
                    .any(|alias| normalized_repository_url(alias) == origin)
                {
                    repository.clone()
                } else {
                    origin
                }
            });
            Some((old_repository, head.shorthand().ok()?.to_string()))
        });
        // Preserve the original delivery identity before set-url. A failed
        // channel change must not turn the next mirror retry into a new install.
        if let Some((old_repository, old_ref)) = &installed {
            config.set_str(DELIVERY_REPOSITORY, old_repository)?;
            config.set_str(DELIVERY_REF, old_ref)?;
        }
        let same_delivery = installed.is_some_and(|(old_repository, old_ref)| {
            old_repository == repository && old_ref == requested_ref
        });
        Ok(Self {
            previous,
            repository,
            requested_ref: requested_ref.to_string(),
            // An explicit channel/ref change or the canonical repository's own
            // force-push retains its rollback semantics. Mirrors have no such authority.
            protect_head: same_delivery
                && normalized_repository_url(url) != normalized_repository_url(canonical),
            expected_sha: None,
        })
    }

    pub(crate) fn with_expected_sha(mut self, expected_sha: Option<git2::Oid>) -> Self {
        self.expected_sha = expected_sha;
        self
    }

    /// Returns None when shallow objects require one bounded deeper fetch.
    pub(crate) fn validated_target(&self, target: &Path) -> UpdaterResult<Option<git2::Oid>> {
        let repo = Repository::open(target)?;
        let fetched = repo.find_reference("FETCH_HEAD")?.peel_to_commit()?.id();
        if let Some(expected) = self.expected_sha
            && fetched != expected
        {
            return Err(UpdaterError::VersionUnavailable(format!(
                "Expected backend version {expected}, but the fetched version is {fetched}"
            )));
        }
        if fetched == self.previous || (!self.protect_head && self.expected_sha.is_none()) {
            return Ok(Some(fetched));
        }
        if let Some(expected) = self.expected_sha {
            return match commit_contains(&repo, fetched, self.previous) {
                Some(true) => Ok(Some(fetched)),
                Some(false) => Err(UpdaterError::VersionUnavailable(format!(
                    "Checked backend version {expected} would not advance installed {}",
                    self.previous
                ))),
                None => Ok(None),
            };
        }
        if commit_contains(&repo, self.previous, fetched) == Some(true) {
            return Err(UpdaterError::Git(format!(
                "stale mirror rejected: {} {} would downgrade installed {} to ancestor {}",
                self.repository, self.requested_ref, self.previous, fetched
            )));
        }
        match commit_contains(&repo, fetched, self.previous) {
            Some(true) => Ok(Some(fetched)),
            Some(false) => Err(UpdaterError::Git(format!(
                "mirror rejected: {} {} does not advance installed {} (fetched {})",
                self.repository, self.requested_ref, self.previous, fetched
            ))),
            None => Ok(None),
        }
    }

    pub(crate) fn require_target(&self, target: &Path) -> UpdaterResult<git2::Oid> {
        self.validated_target(target)?.ok_or_else(|| {
            if let Some(expected) = self.expected_sha {
                return UpdaterError::VersionUnavailable(format!(
                    "Could not verify that checked backend version {expected} advances installed {}",
                    self.previous
                ));
            }
            UpdaterError::Git(format!(
                "mirror history could not verify forward update for {} {}; trying another source",
                self.repository, self.requested_ref
            ))
        })
    }

    pub(crate) fn record_success(&self, target: &Path) -> UpdaterResult<()> {
        let repo = Repository::open(target)?;
        let mut config = repo.config()?;
        config.set_str(DELIVERY_REPOSITORY, &self.repository)?;
        config.set_str(DELIVERY_REF, &self.requested_ref)?;
        Ok(())
    }
}

fn normalized_repository_url(url: &str) -> String {
    url.trim_end_matches('/')
        .trim_end_matches(".git")
        .to_ascii_lowercase()
}

/// Read raw parent IDs instead of revwalk: --depth=1 marks old tips shallow
/// even when the installed repository already contains their parent objects.
pub(crate) fn commit_contains(
    repo: &Repository,
    descendant: git2::Oid,
    ancestor: git2::Oid,
) -> Option<bool> {
    let odb = repo.odb().ok()?;
    let mut pending = vec![descendant];
    let mut visited = HashSet::new();
    let mut incomplete = false;
    while let Some(oid) = pending.pop() {
        if oid == ancestor {
            return Some(true);
        }
        if !visited.insert(oid) {
            continue;
        }
        if visited.len() > 10_000 {
            return None;
        }
        match odb.read(oid) {
            Ok(object) if object.kind() == git2::ObjectType::Commit => {
                // libgit2's Commit::parent_ids also hides shallow parents. The
                // stored commit headers retain the exact parents we must verify.
                for header in object
                    .data()
                    .split(|byte| *byte == b'\n')
                    .take_while(|line| !line.is_empty())
                {
                    if let Some(parent) = header.strip_prefix(b"parent ") {
                        let parent = std::str::from_utf8(parent)
                            .ok()
                            .and_then(|oid| git2::Oid::from_str(oid).ok());
                        match parent {
                            Some(parent) => pending.push(parent),
                            None => incomplete = true,
                        }
                    }
                }
            }
            _ => incomplete = true,
        }
    }
    if incomplete { None } else { Some(false) }
}

/// A ranked repository source URL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RankedSource {
    /// Remote repository URL.
    pub url: String,
    /// Source order. `-1` means temporarily disabled.
    pub order: i32,
}

/// Source ranking file payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SourceRanking {
    /// Ranked sources.
    pub sources: Vec<RankedSource>,
    /// Completed failover cycles where every URL failed.
    pub all_failed_cycles: u8,
    /// Source whose real update/install operation last succeeded.
    #[serde(default)]
    pub preferred_url: Option<String>,
}

impl SourceRanking {
    /// Builds an initial ranking from an ordered URL list.
    pub fn from_urls(urls: &[String]) -> Self {
        Self {
            sources: urls
                .iter()
                .enumerate()
                .map(|(index, url)| RankedSource {
                    url: url.clone(),
                    order: index as i32,
                })
                .collect(),
            all_failed_cycles: 0,
            preferred_url: None,
        }
    }

    /// Returns true when the ranking contains exactly the expected URLs.
    pub fn matches_urls(&self, expected: &[String]) -> bool {
        let mut current = self
            .sources
            .iter()
            .map(|source| source.url.clone())
            .collect::<Vec<_>>();
        let mut expected = expected.to_vec();
        current.sort();
        expected.sort();
        current == expected
    }

    /// Returns active sources sorted by order.
    pub fn active_sources(&self) -> Vec<RankedSource> {
        let mut sources = self
            .sources
            .iter()
            .filter(|source| source.order >= 0)
            .cloned()
            .collect::<Vec<_>>();
        sources.sort_by_key(|source| source.order);
        sources
    }

    /// Marks one source as failed and compacts successful source order.
    pub fn demote_failed(&mut self, url: &str) {
        if self.preferred_url.as_deref() == Some(url) {
            self.preferred_url = None;
        }
        for source in &mut self.sources {
            if source.url == url {
                source.order = -1;
            }
        }
        self.compact_orders();
    }

    /// Compacts non-negative order values while preserving relative order.
    pub fn compact_orders(&mut self) {
        let mut active = self
            .sources
            .iter_mut()
            .filter(|source| source.order >= 0)
            .collect::<Vec<_>>();
        active.sort_by_key(|source| source.order);
        for (index, source) in active.into_iter().enumerate() {
            source.order = index as i32;
        }
    }

    /// Returns true when every source is disabled.
    pub fn all_disabled(&self) -> bool {
        self.sources.iter().all(|source| source.order < 0)
    }

    /// Promotes a successful source so it is tried first on the next run.
    pub fn promote_success(&mut self, url: &str) {
        let previous_order = self
            .sources
            .iter()
            .find(|source| source.url == url)
            .map(|source| source.order)
            .unwrap_or(-1);
        for source in &mut self.sources {
            if source.url == url {
                source.order = 0;
            } else if source.order >= 0 && source.order < previous_order {
                source.order += 1;
            }
        }
        self.compact_orders();
        self.all_failed_cycles = 0;
        self.preferred_url = Some(url.to_string());
    }

    /// Re-enables every source in stable configured order for a new cycle.
    pub fn reenable_all(&mut self) {
        self.preferred_url = None;
        for (index, source) in self.sources.iter_mut().enumerate() {
            source.order = index as i32;
        }
    }
}

const MAX_SOURCE_FAILURE_CYCLES: u8 = 3;

/// Bounded retries for local filesystem conditions while applying an update.
/// A blocking process (for example a running OCR server) usually releases its
/// handle within seconds; beyond that budget the workflow must report the
/// local condition instead of cycling repository sources.
const MAX_LOCAL_UPDATE_RETRIES: u8 = 3;

/// Persistent state machine for selecting and failing over download sources.
pub struct SourceSelector {
    ranking: SourceRanking,
    ranking_path: Option<PathBuf>,
    try_persisted_first: bool,
}

impl SourceSelector {
    /// Loads a persisted preferred source, or starts with an unranked source set.
    pub fn load(path: Option<&Path>, expected_urls: &[String]) -> UpdaterResult<Self> {
        // The retry budget belongs to one operation. A later check must be able
        // to recover after the device comes back online.
        let persisted = load_ranking(path, expected_urls)?
            .filter(|ranking| !(ranking.all_disabled() && ranking.all_failed_cycles >= MAX_SOURCE_FAILURE_CYCLES));
        Ok(Self {
            ranking: persisted
                .clone()
                .unwrap_or_else(|| SourceRanking::from_urls(expected_urls)),
            ranking_path: path.map(Path::to_path_buf),
            try_persisted_first: persisted.is_some_and(|ranking| {
                ranking.preferred_url.as_ref().is_some_and(|preferred| {
                    ranking
                        .sources
                        .iter()
                        .any(|source| &source.url == preferred && source.order >= 0)
                })
            }),
        })
    }

    /// Selects the persisted winner or races all currently enabled sources.
    pub fn next_source<P: SourceProbe + Clone + 'static>(
        &mut self,
        probe_urls: &[(String, String)],
        probe: &P,
        output: &(impl OutputSink + ?Sized),
        label: &str,
    ) -> UpdaterResult<String> {
        loop {
            if self.ranking.all_disabled() {
                self.ranking.all_failed_cycles = self.ranking.all_failed_cycles.saturating_add(1);
                self.persist()?;
                if self.ranking.all_failed_cycles >= MAX_SOURCE_FAILURE_CYCLES {
                    return Err(UpdaterError::Network(format!(
                        "all {label} sources failed after {MAX_SOURCE_FAILURE_CYCLES} complete cycles"
                    )));
                }
                output.line(
                    OutputStyle::Warning,
                    &format!(
                        "All {label} sources failed; re-enabling every source for cycle {} of {MAX_SOURCE_FAILURE_CYCLES}",
                        self.ranking.all_failed_cycles + 1
                    ),
                );
                self.ranking.reenable_all();
                self.try_persisted_first = false;
                self.persist()?;
            }

            if self.try_persisted_first {
                self.try_persisted_first = false;
                if let Some(source) = self.ranking.sources.iter().find(|source| {
                    source.order >= 0
                        && self.ranking.preferred_url.as_deref() == Some(source.url.as_str())
                }) {
                    output.line(
                        OutputStyle::Info,
                        &format!("Trying persisted {label} source {}", source.url),
                    );
                    return Ok(source.url.clone());
                }
            }

            let active = self
                .ranking
                .active_sources()
                .into_iter()
                .filter_map(|source| {
                    probe_urls
                        .iter()
                        .find(|(url, _)| url == &source.url)
                        .cloned()
                })
                .collect::<Vec<_>>();
            if active.is_empty() {
                for source in self.ranking.active_sources() {
                    self.ranking.demote_failed(&source.url);
                }
                self.persist()?;
                continue;
            }
            let race = race_first_source_with_output(&active, probe, output);
            for url in race.failed {
                self.ranking.demote_failed(&url);
            }
            self.persist()?;
            if let Some(url) = race.winner {
                return Ok(url);
            }
        }
    }

    /// Disables a source whose real update/install operation failed.
    pub fn mark_failed(&mut self, url: &str) -> UpdaterResult<()> {
        self.ranking.demote_failed(url);
        self.try_persisted_first = false;
        self.persist()
    }

    /// Persists the successful source as the next run's preferred source.
    pub fn mark_succeeded(&mut self, url: &str) -> UpdaterResult<()> {
        self.ranking.promote_success(url);
        self.try_persisted_first = true;
        self.persist()
    }

    fn persist(&self) -> UpdaterResult<()> {
        if let Some(path) = &self.ranking_path {
            save_ranking(path, &self.ranking)?;
        }
        Ok(())
    }
}

struct SourceRace {
    winner: Option<String>,
    failed: Vec<String>,
}

/// Result of a repository synchronization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoSyncResult {
    /// Repository that was synchronized.
    pub kind: RepositoryKind,
    /// Operation outcome.
    pub status: UpdateStatus,
    /// URL that succeeded.
    pub source_url: String,
    /// Local HEAD SHA after synchronization.
    pub sha: String,
}

/// Options for repository synchronization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoSyncOptions {
    /// Repository kind.
    pub kind: RepositoryKind,
    /// Update channel.
    pub channel: UpdateChannel,
    /// Target directory for the working tree.
    pub target_dir: PathBuf,
    /// Optional JSON file used to persist source ranking.
    pub ranking_path: Option<PathBuf>,
    /// Git implementation used for synchronization.
    pub git_backend: GitBackend,
    /// Exact backend commit authorized by an earlier automatic check.
    pub expected_sha: Option<git2::Oid>,
}

/// Measures whether source URLs are reachable and how long they take.
pub trait SourceProbe: Send + Sync {
    /// Returns a duration for a reachable URL.
    fn measure(&self, url: &str) -> UpdaterResult<Duration>;
}

/// Git backend abstraction used for mock-first tests.
pub trait GitExecutor {
    /// Stops source failover after the owning workflow was cancelled.
    fn check_cancelled(&self) -> UpdaterResult<()> {
        Ok(())
    }
    /// Records the successfully selected delivery even when no reset was needed.
    fn record_delivery(&self, _url: &str, _branch: &str, _target: &Path) -> UpdaterResult<()> {
        Ok(())
    }
    /// Returns whether system Git CLI is available.
    fn has_cli(&self) -> bool;
    /// Runs a shallow CLI clone.
    fn clone_cli(&self, url: &str, branch: &str, target: &Path) -> UpdaterResult<()>;
    /// Runs a shallow CLI fetch/reset update.
    fn update_cli(
        &self,
        url: &str,
        branch: &str,
        target: &Path,
        expected_sha: Option<git2::Oid>,
    ) -> UpdaterResult<()>;
    /// Returns local HEAD SHA using CLI.
    fn local_sha_cli(&self, target: &Path) -> UpdaterResult<String>;
    /// Returns remote branch HEAD SHA.
    fn remote_sha(&self, url: &str, branch: &str) -> UpdaterResult<String>;
    /// Runs a shallow git2 clone.
    fn clone_git2(
        &self,
        url: &str,
        branch: &str,
        target: &Path,
        output: &(impl OutputSink + ?Sized),
    ) -> UpdaterResult<()>;
    /// Runs a shallow git2 fetch/reset update.
    fn update_git2(
        &self,
        url: &str,
        branch: &str,
        target: &Path,
        expected_sha: Option<git2::Oid>,
        output: &(impl OutputSink + ?Sized),
    ) -> UpdaterResult<()>;
    /// Returns local HEAD SHA using git2.
    fn local_sha_git2(&self, target: &Path) -> UpdaterResult<String>;
}

/// Git diagnostics can contain credentials and proxy URLs. Only display fixed
/// categories, never raw stderr from a repository or a credential helper.
pub fn git_probe_reason(stderr: &[u8]) -> &'static str {
    let text = String::from_utf8_lossy(stderr).to_ascii_lowercase();
    if text.contains("undefined symbol")
        || text.contains("shared libraries")
        || text.contains("symbol lookup error")
    {
        "git: shared library error"
    } else if text.contains("could not resolve") {
        "git: DNS failure"
    } else if text.contains("certificate") {
        "git: certificate error"
    } else if text.contains("timed out") {
        "git: timeout"
    } else {
        "git: ls-remote failed"
    }
}

fn probe_failure(url: &str, error: &UpdaterError) -> String {
    let url = url::Url::parse(url)
        .map(|url| url.origin().ascii_serialization())
        .unwrap_or_else(|_| "repository".into());
    match error {
        UpdaterError::Git(reason)
            if matches!(
                reason.as_str(),
                "git: shared library error"
                    | "git: DNS failure"
                    | "git: certificate error"
                    | "git: timeout"
                    | "git: ls-remote failed"
                    | "git: cannot run executable"
            ) =>
        {
            format!("failed          {url} ({reason})")
        }
        _ => format!("failed          {url}"),
    }
}

/// Real source probe that uses `git ls-remote` as a reachability check.
#[derive(Debug, Clone, Copy, Default)]
pub struct GitSourceProbe;

impl SourceProbe for GitSourceProbe {
    /// Handles the measure workflow.
    fn measure(&self, url: &str) -> UpdaterResult<Duration> {
        let start = Instant::now();
        let mut command = git_cli_command()?;
        let output = command
            .arg("-c")
            .arg("credential.interactive=never")
            .arg("ls-remote")
            .arg("--heads")
            .arg(url)
            .arg(DEFAULT_BRANCH)
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .output()
            .map_err(|_| UpdaterError::Git("git: cannot run executable".into()))?;
        if output.status.success() {
            Ok(start.elapsed())
        } else {
            Err(UpdaterError::Git(git_probe_reason(&output.stderr).into()))
        }
    }
}

/// Real source probe for git2-only environments that cannot rely on Git CLI.
#[cfg(not(target_os = "android"))]
#[derive(Debug, Clone, Copy, Default)]
pub struct GitHttpSourceProbe;

#[cfg(not(target_os = "android"))]
impl SourceProbe for GitHttpSourceProbe {
    /// Handles the measure workflow.
    fn measure(&self, url: &str) -> UpdaterResult<Duration> {
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(|error| UpdaterError::Network(error.to_string()))?;
        let probe_url = git_smart_http_probe_url(url);
        let start = Instant::now();
        let response = client
            .get(&probe_url)
            .header("Git-Protocol", "version=2")
            .send()
            .map_err(|error| UpdaterError::Network(error.to_string()))?;
        if response.status().is_success() || response.status().is_redirection() {
            Ok(start.elapsed())
        } else {
            Err(UpdaterError::Network(format!(
                "source probe failed for {url}: HTTP {}",
                response.status()
            )))
        }
    }
}

/// Real Git executor that prefers CLI commands and provides git2 fallback.
#[derive(Debug, Clone, Copy, Default)]
pub struct RealGitExecutor;

impl GitExecutor for RealGitExecutor {
    fn record_delivery(&self, url: &str, branch: &str, target: &Path) -> UpdaterResult<()> {
        GitUpdateGuard::capture(url, branch, target)?.record_success(target)
    }
    /// Returns the has cli result.
    fn has_cli(&self) -> bool {
        git_cli_executable().is_some()
    }

    /// Handles the clone cli workflow.
    fn clone_cli(&self, url: &str, branch: &str, target: &Path) -> UpdaterResult<()> {
        run_git(
            &[
                "-c",
                CLONE_REF_FORMAT,
                "clone",
                "--depth",
                "1",
                "--branch",
                branch,
                url,
                &target.to_string_lossy(),
            ],
            None,
        )
    }

    /// Performs the update cli operation.
    fn update_cli(
        &self,
        url: &str,
        branch: &str,
        target: &Path,
        expected_sha: Option<git2::Oid>,
    ) -> UpdaterResult<()> {
        let guard = GitUpdateGuard::capture(url, branch, target)?.with_expected_sha(expected_sha);
        self.update_cli_guarded(url, branch, target, &guard)
    }

    /// Handles the local sha cli workflow.
    fn local_sha_cli(&self, target: &Path) -> UpdaterResult<String> {
        let mut cmd = git_cli_command()?;
        let output = cmd
            .arg("--git-dir=.git")
            .args(["rev-parse", "--verify", "HEAD^{commit}"])
            .current_dir(target)
            .env("GIT_TERMINAL_PROMPT", "0")
            .output()
            .map_err(|error| UpdaterError::Git(error.to_string()))?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
        } else {
            Err(UpdaterError::Git(
                String::from_utf8_lossy(&output.stderr).trim().to_string(),
            ))
        }
    }

    /// Handles the remote sha workflow.
    fn remote_sha(&self, url: &str, branch: &str) -> UpdaterResult<String> {
        let mut cmd = git_cli_command()?;
        let output = cmd
            .arg("-c")
            .arg("credential.interactive=never")
            .arg("ls-remote")
            .arg("--heads")
            .arg(url)
            .arg(branch)
            .env("GIT_TERMINAL_PROMPT", "0")
            .output()
            .map_err(|error| UpdaterError::Git(error.to_string()))?;
        if !output.status.success() {
            return Err(UpdaterError::Git(
                git_probe_reason(&output.stderr).into(),
            ));
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        stdout
            .split_whitespace()
            .next()
            .filter(|sha| !sha.is_empty())
            .map(ToOwned::to_owned)
            .ok_or_else(|| UpdaterError::Git("remote branch not found".into()))
    }

    /// Handles the clone git2 workflow.
    fn clone_git2(
        &self,
        url: &str,
        branch: &str,
        target: &Path,
        output: &(impl OutputSink + ?Sized),
    ) -> UpdaterResult<()> {
        let mut fetch_options = git2_fetch_options(output);
        fetch_options.depth(1);
        let mut builder = RepoBuilder::new();
        builder.fetch_options(fetch_options);
        builder.branch(branch);
        builder.clone(url, target)?;
        Ok(())
    }

    /// Performs the update git2 operation.
    fn update_git2(
        &self,
        url: &str,
        branch: &str,
        target: &Path,
        expected_sha: Option<git2::Oid>,
        output: &(impl OutputSink + ?Sized),
    ) -> UpdaterResult<()> {
        let guard = GitUpdateGuard::capture(url, branch, target)?.with_expected_sha(expected_sha);
        self.update_git2_guarded(url, branch, target, output, &guard)
    }

    /// Handles the local sha git2 workflow.
    fn local_sha_git2(&self, target: &Path) -> UpdaterResult<String> {
        let repo = Repository::open(target)?;
        let head = repo.head()?.peel_to_commit()?;
        Ok(head.id().to_string())
    }
}

impl RealGitExecutor {
    fn update_cli_guarded(
        &self,
        url: &str,
        branch: &str,
        target: &Path,
        guard: &GitUpdateGuard,
    ) -> UpdaterResult<()> {
        run_git(&["remote", "set-url", "origin", url], Some(target))?;
        run_git(&["fetch", "--depth", "1", "origin", branch], Some(target))?;
        if guard.validated_target(target)?.is_none() {
            run_git(&["fetch", "--depth", "64", "origin", branch], Some(target))?;
        }
        let verified = guard.require_target(target)?;
        // A failed hard reset is a local condition (locked file, permission,
        // stale lock), not a source failure: mirror failover cannot fix it.
        // The Git error text already names the blocking file or lock.
        run_git(&["reset", "--hard", &verified.to_string()], Some(target))
            .map_err(|error| local_workspace_error(target, error))?;
        // Keep Git's normal automatic maintenance and recovery reflog.
        guard.record_success(target)
    }

    fn update_git2_guarded(
        &self,
        url: &str,
        branch: &str,
        target: &Path,
        output: &(impl OutputSink + ?Sized),
        guard: &GitUpdateGuard,
    ) -> UpdaterResult<()> {
        let repo = Repository::open(target)?;
        if repo.find_remote("origin").is_ok() {
            repo.remote_set_url("origin", url)?;
        } else {
            repo.remote("origin", url)?;
        }
        let mut remote = repo.find_remote("origin")?;
        let mut fetch_options = git2_fetch_options(output);
        fetch_options.depth(1);
        remote.fetch(&[branch], Some(&mut fetch_options), None)?;
        if guard.validated_target(target)?.is_none() {
            fetch_options.depth(64);
            remote.fetch(&[branch], Some(&mut fetch_options), None)?;
        }
        let verified = guard.require_target(target)?;
        let object = repo.find_object(verified, Some(git2::ObjectType::Commit))?;
        let index_lock = repo.path().join("index.lock");
        match fs::symlink_metadata(&index_lock) {
            Ok(_) => {
                return Err(local_workspace_error(
                    target,
                    format!(
                        "Git index is locked at {}. Check for an active Git operation before removing a stale lock",
                        index_lock.display()
                    ),
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(local_workspace_error(target, error)),
        }
        remove_git_index(target)?;
        // A failed hard reset is a local condition (locked file, permission,
        // stale lock), not a source failure: mirror failover cannot fix it.
        // The git2 error text already names the blocking file or lock.
        repo.reset(&object, git2::ResetType::Hard, None)
            .map_err(|error| local_workspace_error(target, error))?;
        guard.record_success(target)
    }
}

/// Synchronizes repositories with source ranking and Git fallback behavior.
pub struct RepoManager<E> {
    executor: E,
}

impl<E: GitExecutor> RepoManager<E> {
    /// Creates a repository manager using the provided Git executor.
    pub fn new(executor: E) -> Self {
        Self { executor }
    }

    /// Synchronizes one repository by trying ranked sources in order.
    pub fn sync(
        &self,
        options: &RepoSyncOptions,
        probe: &(impl SourceProbe + Clone + 'static),
        output: &(impl OutputSink + ?Sized),
    ) -> UpdaterResult<RepoSyncResult> {
        self.executor.check_cancelled()?;
        let target =
            prepare_repository_target(&options.target_dir, options.git_backend, &self.executor)?;
        let expected_urls = repository_urls(options.kind, options.channel);
        if options.git_backend == GitBackend::GitCli && !self.executor.has_cli() {
            return Err(UpdaterError::Git(
                "Git CLI backend selected, but system git is unavailable".to_string(),
            ));
        }
        let branch = repository_branch(options.kind)?;
        let mut last_error: Option<UpdaterError> = None;
        let mut can_keep_installed = options.expected_sha.is_some();
        let probe_urls = expected_urls
            .iter()
            .map(|url| (url.clone(), url.clone()))
            .collect::<Vec<_>>();
        let mut selector = SourceSelector::load(options.ranking_path.as_deref(), &expected_urls)?;

        loop {
            self.executor.check_cancelled()?;
            let source_url = match selector.next_source(
                &probe_urls,
                probe,
                output,
                &format!("{} repository", options.kind.as_str()),
            ) {
                Ok(url) => url,
                Err(error) => {
                    let detail = last_error
                        .map(|last| format!("; last error: {}", last.message()))
                        .unwrap_or_default();
                    let message = format!("{}{detail}", error.message());
                    return Err(if can_keep_installed {
                        UpdaterError::VersionUnavailable(message)
                    } else {
                        UpdaterError::Git(message)
                    });
                }
            };
            match self.sync_source(options, &source_url, &branch, &target, output) {
                Ok(result) => {
                    selector.mark_succeeded(&source_url)?;
                    return Ok(result);
                }
                Err(error @ (UpdaterError::Cancelled | UpdaterError::Local(_))) => {
                    return Err(error);
                }
                Err(error) => {
                    self.executor.check_cancelled()?;
                    output.line(OutputStyle::Warning, &format!("{error}"));
                    can_keep_installed &= matches!(error, UpdaterError::VersionUnavailable(_));
                    selector.mark_failed(&source_url)?;
                    last_error = Some(error);
                }
            }
        }
    }

    /// Synchronizes the selected source without invoking the automatic selector.
    #[cfg(not(target_os = "android"))]
    pub(crate) fn sync_from(
        &self,
        options: &RepoSyncOptions,
        url: &str,
        output: &(impl OutputSink + ?Sized),
    ) -> UpdaterResult<RepoSyncResult> {
        self.executor.check_cancelled()?;
        let target =
            prepare_repository_target(&options.target_dir, options.git_backend, &self.executor)?;
        self.sync_source(
            options,
            url,
            &repository_branch(options.kind)?,
            &target,
            output,
        )
    }

    fn sync_source(
        &self,
        options: &RepoSyncOptions,
        url: &str,
        branch: &str,
        target: &RepositoryTarget,
        output: &(impl OutputSink + ?Sized),
    ) -> UpdaterResult<RepoSyncResult> {
        // Git may understand a newer reference format than libgit2. Only
        // accept a verified no-op: neither reset nor edit delivery metadata
        // without the normal GitUpdateGuard.
        if let RepositoryTarget::ReadOnly { sha, error } = target {
            self.executor.check_cancelled()?;
            let remote = self.executor.remote_sha(url, branch)?;
            self.executor.check_cancelled()?;
            if &remote != sha
                || options
                    .expected_sha
                    .is_some_and(|expected| expected.to_string() != remote)
            {
                return Err(error.clone());
            }
            output.line(
                OutputStyle::Success,
                &format!(
                    "{} repository already at {sha} (read-only Git check)",
                    options.target_dir.display()
                ),
            );
            return Ok(RepoSyncResult {
                kind: options.kind,
                status: UpdateStatus::Skipped,
                source_url: url.to_owned(),
                sha: remote,
            });
        }
        let is_update = matches!(target, RepositoryTarget::Checkout);
        let mut retries = 0;
        loop {
            match self.sync_source_once(options, url, branch, is_update, output) {
                Err(error @ (UpdaterError::Local(_) | UpdaterError::Io(_))) => {
                    self.executor.check_cancelled()?;
                    if retries == MAX_LOCAL_UPDATE_RETRIES {
                        output.line(OutputStyle::Error, &format!("{error}"));
                        return Err(UpdaterError::Local(format!(
                            "{error}; close any process using {} and retry",
                            options.target_dir.display()
                        )));
                    }
                    retries += 1;
                    output.line(
                        OutputStyle::Warning,
                        &format!(
                            "{error}; retrying the same source ({retries}/{MAX_LOCAL_UPDATE_RETRIES})"
                        ),
                    );
                    thread::sleep(Duration::from_millis(500 * u64::from(retries)));
                }
                result => return result,
            }
        }
    }

    fn sync_source_once(
        &self,
        options: &RepoSyncOptions,
        url: &str,
        branch: &str,
        is_update: bool,
        output: &(impl OutputSink + ?Sized),
    ) -> UpdaterResult<RepoSyncResult> {
        self.executor.check_cancelled()?;
        output.line(
            OutputStyle::Info,
            &format!(
                "Synchronizing {} repository from {url}",
                options.kind.as_str()
            ),
        );
        let target = &options.target_dir;
        let git_backend = options.git_backend;
        let expected_sha = options.expected_sha;
        let result = |status, sha| RepoSyncResult {
            kind: options.kind,
            status,
            source_url: url.to_owned(),
            sha,
        };
        let can_check_remote = git_backend != GitBackend::Git2 && self.executor.has_cli();
        if (is_update || expected_sha.is_some())
            && can_check_remote
            && let Ok(remote_sha) = self.executor.remote_sha(url, branch)
        {
            if let Some(expected) = expected_sha
                && git2::Oid::from_str(&remote_sha).ok() != Some(expected)
            {
                return Err(UpdaterError::VersionUnavailable(format!(
                    "Source {url} has {remote_sha}, awaiting checked backend version {expected}"
                )));
            }
            if is_update
                && let Ok(local_sha) = self.local_sha(target, git_backend)
                && local_sha == remote_sha
            {
                self.executor.check_cancelled()?;
                self.executor.record_delivery(url, branch, target)?;
                output.line(
                    OutputStyle::Success,
                    &format!("{} repository already at {local_sha}", target.display()),
                );
                return Ok(result(UpdateStatus::Skipped, local_sha));
            }
        }

        // A failed CLI clone may leave files behind. Give every attempt, including
        // git2 fallback, a fresh directory that only this operation owns.
        let attempt = |cli: bool| {
            self.executor.check_cancelled()?;
            if is_update {
                if cli {
                    self.executor
                        .update_cli(url, branch, target, expected_sha)?;
                } else {
                    self.executor
                        .update_git2(url, branch, target, expected_sha, output)?;
                }
                self.executor.check_cancelled()?;
                return Ok(result(
                    UpdateStatus::Updated,
                    self.local_sha(target, git_backend)?,
                ));
            }

            let parent = target
                .parent()
                .ok_or_else(|| local_workspace_error(target, "Invalid clone path"))?;
            fs::create_dir_all(parent)?;
            let staging = tempfile::Builder::new()
                .prefix("clone-")
                .tempdir_in(parent)?;
            let candidate = staging.path();
            if cli {
                self.executor.clone_cli(url, branch, candidate)?;
            } else {
                self.executor.clone_git2(url, branch, candidate, output)?;
            }
            self.executor.check_cancelled()?;
            let sha = self.local_sha(candidate, git_backend)?;
            if let Some(expected) = expected_sha
                && git2::Oid::from_str(&sha).ok() != Some(expected)
            {
                return Err(UpdaterError::VersionUnavailable(format!(
                    "Source {url} delivered {sha}, awaiting checked backend version {expected}"
                )));
            }
            self.executor.record_delivery(url, branch, candidate)?;
            self.executor.check_cancelled()?;
            fs::rename(candidate, target).map_err(|error| local_workspace_error(target, error))?;
            Ok(result(UpdateStatus::Installed, sha))
        };
        match git_backend {
            GitBackend::GitCli if !self.executor.has_cli() => Err(UpdaterError::Git(
                "Git CLI backend selected, but system git is unavailable".to_string(),
            )),
            GitBackend::GitCli => attempt(true),
            GitBackend::Auto if self.executor.has_cli() => match attempt(true) {
                Err(
                    error @ (UpdaterError::Cancelled
                    | UpdaterError::VersionUnavailable(_)
                    | UpdaterError::Local(_)
                    | UpdaterError::Io(_)),
                ) => Err(error),
                Err(error) => {
                    output.line(
                        OutputStyle::Warning,
                        &format!("Git CLI failed; falling back to git2: {error}"),
                    );
                    attempt(false)
                }
                result => result,
            },
            GitBackend::Auto | GitBackend::Git2 => attempt(false),
        }
    }

    /// Handles the local sha workflow.
    fn local_sha(&self, target: &Path, git_backend: GitBackend) -> UpdaterResult<String> {
        match git_backend {
            GitBackend::GitCli => self.executor.local_sha_cli(target),
            GitBackend::Git2 => self.executor.local_sha_git2(target),
            GitBackend::Auto => {
                if self.executor.has_cli() {
                    self.executor
                        .local_sha_cli(target)
                        .or_else(|_| self.executor.local_sha_git2(target))
                } else {
                    self.executor.local_sha_git2(target)
                }
            }
        }
    }
}

/// Reads a branch directly from a Git smart HTTP advertisement when Git CLI is unavailable.
#[cfg(not(target_os = "android"))]
pub fn git_http_branch_sha(url: &str, branch: &str, timeout: Duration) -> UpdaterResult<String> {
    use std::io::Read;

    let response = reqwest::blocking::Client::builder()
        .timeout(timeout)
        .build()
        .and_then(|client| client.get(git_smart_http_probe_url(url)).send())
        .and_then(reqwest::blocking::Response::error_for_status)
        .map_err(|error| UpdaterError::Network(error.to_string()))?;
    let mut refs = Vec::new();
    response.take(4 * 1024 * 1024).read_to_end(&mut refs)?;
    let branch_ref = format!("refs/heads/{branch}");
    advertised_git_ref(&refs, &branch_ref)
        .ok_or_else(|| UpdaterError::Git(format!("Remote branch {branch} not found at {url}")))
}

#[cfg(not(target_os = "android"))]
fn advertised_git_ref(mut refs: &[u8], requested: &str) -> Option<String> {
    while let Some(header) = refs.get(..4) {
        let size = usize::from_str_radix(std::str::from_utf8(header).ok()?, 16).ok()?;
        if size == 0 {
            refs = &refs[4..];
            continue;
        }
        let packet = refs.get(4..size)?;
        refs = &refs[size..];
        let line = std::str::from_utf8(packet.split(|&byte| byte == 0).next()?).ok()?;
        if let Some((sha, name)) = line.trim_end().split_once(' ')
            && name == requested
        {
            return git2::Oid::from_str(sha).ok().map(|oid| oid.to_string());
        }
    }
    None
}

/// Returns the ordered source URLs for a repository and channel.
pub fn repository_urls(kind: RepositoryKind, channel: UpdateChannel) -> Vec<String> {
    let source = match (kind, channel) {
        (RepositoryKind::Main, UpdateChannel::Stable) => &constants::MAIN_REPO_SRC,
        (RepositoryKind::Main, UpdateChannel::Dev) => &constants::MAIN_REPO_SRC_DEV,
        (RepositoryKind::Cpp, _) => &constants::CPP_REPO_SRC,
    };
    std::iter::once(source.main)
        .chain(source.proxy.iter().copied())
        .map(ToOwned::to_owned)
        .collect()
}

/// Returns the branch name for a repository on the current platform.
pub fn repository_branch(kind: RepositoryKind) -> UpdaterResult<String> {
    match kind {
        RepositoryKind::Main => Ok(DEFAULT_BRANCH.to_string()),
        RepositoryKind::Cpp => cpp_branch_for(std::env::consts::OS, std::env::consts::ARCH),
    }
}

/// Maps OS and architecture to the Cpp prebuild branch.
pub fn cpp_branch_for(os: &str, arch: &str) -> UpdaterResult<String> {
    match (os, arch) {
        ("windows", "x86_64" | "amd64") => Ok("windows-x64".to_string()),
        ("linux", "x86_64" | "amd64") => Ok("linux-x64".to_string()),
        ("macos", "aarch64" | "arm64") => Ok("macos-arm64".to_string()),
        _ => Err(UpdaterError::Git(format!(
            "unsupported Cpp repository platform: {os}/{arch}"
        ))),
    }
}

/// Loads a ranking file or benchmarks sources when it is missing or stale.
pub fn load_or_benchmark_ranking(
    path: Option<&Path>,
    expected_urls: &[String],
    probe: &impl SourceProbe,
) -> UpdaterResult<SourceRanking> {
    load_or_benchmark_ranking_with_output(path, expected_urls, probe, &crate::NoopOutput)
}

/// Loads a ranking file or benchmarks sources with terminal repaint output.
pub fn load_or_benchmark_ranking_with_output(
    path: Option<&Path>,
    expected_urls: &[String],
    probe: &impl SourceProbe,
    output: &(impl OutputSink + ?Sized),
) -> UpdaterResult<SourceRanking> {
    if let Some(path) = path
        && path.exists()
    {
        let content = fs::read_to_string(path)?;
        let ranking: SourceRanking = serde_json::from_str(&content)
            .map_err(|error| UpdaterError::Config(error.to_string()))?;
        if ranking.matches_urls(expected_urls) && !ranking.all_disabled() {
            return Ok(ranking);
        }
    }
    Ok(benchmark_sources_with_output(expected_urls, probe, output))
}

/// Loads a valid persisted ranking without performing a new benchmark.
fn load_ranking(
    path: Option<&Path>,
    expected_urls: &[String],
) -> UpdaterResult<Option<SourceRanking>> {
    let Some(path) = path else {
        return Ok(None);
    };
    if !path.exists() {
        return Ok(None);
    }
    let content = fs::read_to_string(path)?;
    let ranking: SourceRanking =
        serde_json::from_str(&content).map_err(|error| UpdaterError::Config(error.to_string()))?;
    Ok(ranking.matches_urls(expected_urls).then_some(ranking))
}

/// Loads a ranking file or returns the expected URLs in their configured order.
pub fn load_or_default_ranking(
    path: Option<&Path>,
    expected_urls: &[String],
) -> UpdaterResult<SourceRanking> {
    if let Some(path) = path
        && path.exists()
    {
        let content = fs::read_to_string(path)?;
        let ranking: SourceRanking = serde_json::from_str(&content)
            .map_err(|error| UpdaterError::Config(error.to_string()))?;
        if ranking.matches_urls(expected_urls) && !ranking.all_disabled() {
            return Ok(ranking);
        }
    }
    Ok(SourceRanking::from_urls(expected_urls))
}

/// Benchmarks sources and returns a sorted ranking.
pub fn benchmark_sources(expected_urls: &[String], probe: &impl SourceProbe) -> SourceRanking {
    benchmark_sources_with_output(expected_urls, probe, &crate::NoopOutput)
}

/// Benchmarks sources and renders multi-line status when terminal output exists.
pub fn benchmark_sources_with_output(
    expected_urls: &[String],
    probe: &impl SourceProbe,
    output: &(impl OutputSink + ?Sized),
) -> SourceRanking {
    let source_probes = expected_urls
        .iter()
        .map(|url| (url.clone(), url.clone()))
        .collect::<Vec<_>>();
    benchmark_source_probes_with_output(&source_probes, probe, output)
}

/// Benchmarks source URLs using separate probe URLs.
///
/// The returned ranking always stores the source URL. The probe URL is used
/// only for reachability measurement, which is useful for mirror roots that are
/// consumed by a tool but do not respond successfully themselves.
pub fn benchmark_source_probes_with_output(
    source_probes: &[(String, String)],
    probe: &impl SourceProbe,
    output: &(impl OutputSink + ?Sized),
) -> SourceRanking {
    let mut measured = Vec::new();
    let mut failed = Vec::new();
    let mut statuses = source_probes
        .iter()
        .map(|(url, _)| format!("pending  {url}"))
        .collect::<Vec<_>>();
    let mut repaint = output
        .thread_output()
        .map(|term| term.log().block_repaint());

    for (index, (url, _)) in source_probes.iter().enumerate() {
        statuses[index] = format!("testing  {url}");
    }
    render_probe_status(&mut repaint, &statuses);

    thread::scope(|scope| {
        let (tx, rx) = mpsc::channel();
        for (index, (source_url, probe_url)) in source_probes.iter().enumerate() {
            let tx = tx.clone();
            scope.spawn(move || {
                let result = probe.measure(probe_url);
                let _ = tx.send((index, source_url.clone(), result));
            });
        }
        drop(tx);

        for (index, url, result) in rx {
            match result {
                Ok(duration) => {
                    statuses[index] = format!("ok       {:>5} ms  {url}", duration.as_millis());
                    measured.push((url, duration));
                }
                Err(error) => {
                    statuses[index] = probe_failure(&url, &error);
                    failed.push(url);
                }
            }
            render_probe_status(&mut repaint, &statuses);
        }
    });
    if let Some(repaint) = &mut repaint {
        repaint.finish();
    }
    measured.sort_by_key(|(_, duration)| *duration);
    let mut sources = measured
        .into_iter()
        .enumerate()
        .map(|(index, (url, _))| RankedSource {
            url,
            order: index as i32,
        })
        .collect::<Vec<_>>();
    sources.extend(
        failed
            .into_iter()
            .map(|url| RankedSource { url, order: -1 }),
    );
    SourceRanking {
        sources,
        all_failed_cycles: 0,
        preferred_url: None,
    }
}

/// Races enabled sources and returns as soon as the first probe succeeds.
///
/// Probe workers own their inputs and are intentionally detached after a
/// winner is found, so a slow source cannot delay the real download/update.
fn race_first_source_with_output<P: SourceProbe + Clone + 'static>(
    source_probes: &[(String, String)],
    probe: &P,
    output: &(impl OutputSink + ?Sized),
) -> SourceRace {
    let mut statuses = source_probes
        .iter()
        .map(|(url, _)| format!("testing  {url}"))
        .collect::<Vec<_>>();
    let mut repaint = output
        .thread_output()
        .map(|term| term.log().block_repaint());
    render_probe_status(&mut repaint, &statuses);

    let (tx, rx) = mpsc::channel();
    for (index, (source_url, probe_url)) in source_probes.iter().cloned().enumerate() {
        let tx = tx.clone();
        let probe = probe.clone();
        thread::spawn(move || {
            let result = probe.measure(&probe_url);
            let _ = tx.send((index, source_url, result));
        });
    }
    drop(tx);

    let mut failed = Vec::new();
    for (index, url, result) in rx {
        match result {
            Ok(duration) => {
                statuses[index] = format!("selected {:>5} ms  {url}", duration.as_millis());
                render_probe_status(&mut repaint, &statuses);
                if let Some(repaint) = &mut repaint {
                    repaint.finish();
                }
                return SourceRace {
                    winner: Some(url),
                    failed,
                };
            }
            Err(error) => {
                statuses[index] = probe_failure(&url, &error);
                failed.push(url);
                render_probe_status(&mut repaint, &statuses);
            }
        }
    }
    if let Some(repaint) = &mut repaint {
        repaint.finish();
    }
    SourceRace {
        winner: None,
        failed,
    }
}

/// Handles the render probe status workflow.
fn render_probe_status(
    repaint: &mut Option<baas_term::threader::ThreadBlockRepaint>,
    statuses: &[String],
) {
    if let Some(repaint) = repaint {
        let lines = statuses.iter().map(String::as_str).collect::<Vec<_>>();
        repaint.render(ThreadLogStyle::Muted, lines);
    }
}

/// Saves source ranking to a JSON file.
pub fn save_ranking(path: &Path, ranking: &SourceRanking) -> UpdaterResult<()> {
    use std::io::Write;

    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let content = serde_json::to_string_pretty(ranking)
        .map_err(|error| UpdaterError::Config(error.to_string()))?;
    // Both background checks and the updater use this ranking.
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(content.as_bytes())?;
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}

static GIT_CLI_EXECUTABLE: OnceLock<Option<PathBuf>> = OnceLock::new();

#[cfg(target_os = "macos")]
const MACOS_GIT_SHIM_PATH: &str = "/usr/bin/git";

/// Returns the cached path to a usable Git CLI executable, if available.
///
/// On macOS, skips the `/usr/bin/git` shim when Xcode Command Line Tools are
/// not installed (checked silently via `xcode-select -p`) so launching from
/// Finder/Dock never triggers the interactive CLT installer dialog, and falls
/// back to standard Homebrew/local binary locations.
pub fn git_cli_executable() -> Option<&'static Path> {
    cached_git_cli(&GIT_CLI_EXECUTABLE, detect_git_cli)
}

fn cached_git_cli<F>(cache: &OnceLock<Option<PathBuf>>, detect: F) -> Option<&Path>
where
    F: FnOnce() -> Option<PathBuf>,
{
    cache.get_or_init(detect).as_deref()
}

fn git_cli_command() -> UpdaterResult<Command> {
    let git = git_cli_executable()
        .ok_or_else(|| UpdaterError::Git("git CLI executable not found".to_string()))?;
    let mut command = Command::new(git);
    hide_command_window(&mut command);
    configure_git_cli_command(&mut command);
    Ok(command)
}

#[cfg(not(target_os = "macos"))]
fn detect_git_cli() -> Option<PathBuf> {
    let git = PathBuf::from("git");
    verify_git_cli(&git).then_some(git)
}

#[cfg(target_os = "macos")]
fn detect_git_cli() -> Option<PathBuf> {
    let fallback_dirs = [Path::new("/opt/homebrew/bin"), Path::new("/usr/local/bin")];
    discover_macos_git_cli(
        std::env::var_os("PATH").as_deref(),
        &fallback_dirs,
        Path::new(MACOS_GIT_SHIM_PATH),
        macos_has_xcode_clt,
        verify_git_cli,
    )
}

fn verify_git_cli(git: &Path) -> bool {
    let mut command = Command::new(git);
    hide_command_window(&mut command);
    configure_git_cli_command(&mut command);
    command
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

#[cfg(target_os = "macos")]
fn macos_has_xcode_clt() -> bool {
    let Ok(output) = Command::new("/usr/bin/xcode-select")
        .arg("-p")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let developer_dir = String::from_utf8_lossy(&output.stdout);
    let developer_dir = developer_dir.trim();
    !developer_dir.is_empty() && has_macos_developer_git(Path::new(developer_dir))
}

#[cfg(any(target_os = "macos", test))]
fn has_macos_developer_git(developer_dir: &Path) -> bool {
    developer_dir.is_dir()
        && (is_executable_file(&developer_dir.join("usr/bin/git"))
            || is_executable_file(
                &developer_dir.join("Toolchains/XcodeDefault.xctoolchain/usr/bin/git"),
            ))
}

#[cfg(any(target_os = "macos", test))]
fn is_executable_file(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

#[cfg(any(target_os = "macos", test))]
fn is_macos_git_shim(candidate: &Path, shim_path: &Path) -> bool {
    if candidate == shim_path {
        return true;
    }
    let canonical_shim = fs::canonicalize(shim_path).unwrap_or_else(|_| shim_path.to_path_buf());
    fs::canonicalize(candidate)
        .ok()
        .is_some_and(|resolved| resolved == canonical_shim)
}

#[cfg(any(target_os = "macos", test))]
fn discover_macos_git_cli<FClt, FVerify>(
    path_env: Option<&std::ffi::OsStr>,
    fallback_dirs: &[&Path],
    shim_path: &Path,
    has_xcode_clt: FClt,
    verify_git: FVerify,
) -> Option<PathBuf>
where
    FClt: Fn() -> bool,
    FVerify: Fn(&Path) -> bool,
{
    let mut seen = HashSet::new();
    let mut clt_available: Option<bool> = None;

    let path_candidates = path_env
        .into_iter()
        .flat_map(std::env::split_paths)
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| dir.join("git"));
    let fallback_candidates = fallback_dirs.iter().map(|dir| dir.join("git"));

    for candidate in path_candidates.chain(fallback_candidates) {
        if !seen.insert(candidate.clone()) {
            continue;
        }
        if !is_executable_file(&candidate) {
            continue;
        }
        if is_macos_git_shim(&candidate, shim_path) {
            let available = *clt_available.get_or_insert_with(&has_xcode_clt);
            if !available {
                continue;
            }
        }
        if verify_git(&candidate) {
            return Some(candidate);
        }
    }

    None
}

/// Performs the run git operation.
fn run_git(args: &[&str], cwd: Option<&Path>) -> UpdaterResult<()> {
    let mut command = git_cli_command()?;
    command
        .arg("-c")
        .arg("credential.interactive=never")
        .args(args);
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    let output = command
        .output()
        .map_err(|error| UpdaterError::Git(error.to_string()))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(UpdaterError::Git(
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ))
    }
}

/// Apply the same host environment and noninteractive options to every Git CLI probe.
pub fn configure_git_cli_command(command: &mut Command) {
    baas_term::processor::configure_host_command(command);
    command
        .arg("-c")
        .arg("credential.helper=")
        .arg("-c")
        .arg("credential.interactive=never")
        .arg("-c")
        .arg("core.askPass=echo")
        .arg("-c")
        .arg("core.sshCommand=ssh -o BatchMode=yes")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("GCM_MODAL_PROMPT", "0")
        .env("GIT_ASKPASS", "echo")
        .env("SSH_ASKPASS", "echo");
}

/// Handles the git smart http probe url workflow.
#[cfg(not(target_os = "android"))]
fn git_smart_http_probe_url(url: &str) -> String {
    format!(
        "{}/info/refs?service=git-upload-pack",
        url.trim_end_matches('/')
    )
}

/// Handles the hide command window workflow.
#[cfg(target_os = "windows")]
fn hide_command_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x08000000);
}

/// Handles the hide command window workflow.
#[cfg(not(target_os = "windows"))]
fn hide_command_window(_command: &mut Command) {}

/// Handles the git2 fetch options workflow.
fn git2_fetch_options(output: &(impl OutputSink + ?Sized)) -> FetchOptions<'_> {
    let mut callbacks = RemoteCallbacks::new();
    let term = output.thread_output().cloned();
    let mut progress: Option<ThreadProgressBar> = None;
    callbacks.transfer_progress(move |stats| {
        let total = stats.total_objects() as u64;
        let received = stats.received_objects() as u64;
        if total > 0 {
            if progress.is_none()
                && let Some(term) = term.clone()
            {
                progress = Some(term.progress_bar("git2 transfer", total, 30));
            }
            if let Some(progress_bar) = progress.as_mut() {
                progress_bar.set(received, format!("{received}/{total} objects"));
                if received >= total {
                    progress_bar.finish(ThreadLogStyle::Success, "git2 transfer complete");
                    progress = None;
                }
            }
        }
        true
    });
    let mut fetch_options = FetchOptions::new();
    fetch_options.remote_callbacks(callbacks);
    fetch_options
}

enum RepositoryTarget {
    Vacant,
    Checkout,
    ReadOnly { sha: String, error: UpdaterError },
}

/// Only a missing target can receive a new clone. An unreadable checkout
/// is a local error, never evidence that the updater owns its contents.
fn prepare_repository_target(
    target: &Path,
    backend: GitBackend,
    executor: &impl GitExecutor,
) -> UpdaterResult<RepositoryTarget> {
    if !target.is_absolute() {
        return Err(local_workspace_error(
            target,
            "An absolute repository path is required",
        ));
    }
    match fs::symlink_metadata(target) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(RepositoryTarget::Vacant);
        }
        Err(error) => return Err(local_workspace_error(target, error)),
        Ok(_) => {}
    }
    if !target.join(".git").exists() {
        return Err(local_workspace_error(
            target,
            "Expected an existing Git working tree",
        ));
    }
    match Repository::open(target) {
        Ok(repo) if !repo.is_bare() => Ok(RepositoryTarget::Checkout),
        Ok(_) => Err(local_workspace_error(
            target,
            "Cannot update a bare repository",
        )),
        Err(cause) => {
            let error = local_workspace_error(
                target,
                format!(
                    "Cannot open the existing Git checkout ({cause}). Check its metadata or choose a new empty backend directory"
                ),
            );
            if backend != GitBackend::Git2
                && executor.has_cli()
                && let Ok(sha) = executor.local_sha_cli(target)
                && git2::Oid::from_str(&sha).is_ok()
            {
                return Ok(RepositoryTarget::ReadOnly { sha, error });
            }
            Err(error)
        }
    }
}

/// Removes the existing Git index before a hard reset.
fn remove_git_index(target: &Path) -> UpdaterResult<()> {
    let index_path = target.join(".git").join("index");
    match fs::remove_file(&index_path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// Marks a failure that happened while applying an already-fetched update to
/// the local working tree. Retrying another mirror cannot repair these, so
/// the error keeps its original detail and names the affected path.
pub(crate) fn local_workspace_error(target: &Path, error: impl std::fmt::Display) -> UpdaterError {
    UpdaterError::Local(format!("{error}; local path {}", target.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::VecDeque,
        sync::{
            Arc, Mutex,
            atomic::{AtomicUsize, Ordering},
        },
    };

    #[derive(Clone)]
    struct Probe {
        ok: Vec<String>,
    }

    impl SourceProbe for Probe {
        /// Handles the measure workflow.
        fn measure(&self, url: &str) -> UpdaterResult<Duration> {
            if self.ok.iter().any(|item| item == url) {
                Ok(Duration::from_millis(if url.contains("fast") {
                    1
                } else {
                    10
                }))
            } else {
                Err(UpdaterError::Network("fail".to_string()))
            }
        }
    }

    #[derive(Default)]
    struct MockGit {
        has_cli: bool,
        remote_sha: String,
        cli_results: Mutex<VecDeque<UpdaterResult<()>>>,
        git2_error: Option<String>,
        local_error: Option<String>,
        calls: Arc<Mutex<Vec<String>>>,
        record_real_delivery: bool,
    }

    impl MockGit {
        /// Handles the with cli failure then git2 workflow.
        fn with_cli_failure_then_git2() -> Self {
            let mut cli_results = VecDeque::new();
            cli_results.push_back(Err(UpdaterError::Git("cli failed".to_string())));
            Self {
                has_cli: true,
                remote_sha: "remote-sha".to_string(),
                cli_results: Mutex::new(cli_results),
                git2_error: None,
                local_error: None,
                calls: Arc::new(Mutex::new(Vec::new())),
                record_real_delivery: false,
            }
        }

        /// Handles the with local error workflow.
        fn with_local_error(message: &str) -> Self {
            Self {
                has_cli: true,
                remote_sha: "remote-sha".to_string(),
                cli_results: Mutex::new(VecDeque::new()),
                git2_error: None,
                local_error: Some(message.to_string()),
                calls: Arc::new(Mutex::new(Vec::new())),
                record_real_delivery: false,
            }
        }

        /// Handles the up to date workflow.
        fn up_to_date() -> Self {
            Self {
                has_cli: true,
                remote_sha: "cli-sha".to_string(),
                cli_results: Mutex::new(VecDeque::new()),
                git2_error: None,
                local_error: None,
                calls: Arc::new(Mutex::new(Vec::new())),
                record_real_delivery: false,
            }
        }

        /// Handles the git2 failure workflow.
        fn git2_failure(message: &str) -> Self {
            Self {
                has_cli: true,
                remote_sha: "remote-sha".to_string(),
                cli_results: Mutex::new(VecDeque::new()),
                git2_error: Some(message.to_string()),
                local_error: None,
                calls: Arc::new(Mutex::new(Vec::new())),
                record_real_delivery: false,
            }
        }
    }

    impl GitExecutor for MockGit {
        fn record_delivery(&self, url: &str, branch: &str, target: &Path) -> UpdaterResult<()> {
            if self.record_real_delivery {
                RealGitExecutor.record_delivery(url, branch, target)
            } else {
                Ok(())
            }
        }
        /// Returns the has cli result.
        fn has_cli(&self) -> bool {
            self.has_cli
        }

        /// Handles the clone cli workflow.
        fn clone_cli(&self, url: &str, branch: &str, _target: &Path) -> UpdaterResult<()> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("clone_cli:{url}:{branch}"));
            self.cli_results
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Ok(()))
        }

        /// Performs the update cli operation.
        fn update_cli(
            &self,
            url: &str,
            branch: &str,
            _target: &Path,
            _expected_sha: Option<git2::Oid>,
        ) -> UpdaterResult<()> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("update_cli:{url}:{branch}"));
            if let Some(error) = &self.local_error {
                return Err(UpdaterError::Local(error.clone()));
            }
            self.cli_results
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Ok(()))
        }

        /// Handles the local sha cli workflow.
        fn local_sha_cli(&self, _target: &Path) -> UpdaterResult<String> {
            Ok("cli-sha".to_string())
        }

        /// Handles the remote sha workflow.
        fn remote_sha(&self, _url: &str, _branch: &str) -> UpdaterResult<String> {
            Ok(self.remote_sha.clone())
        }

        /// Handles the clone git2 workflow.
        fn clone_git2(
            &self,
            url: &str,
            branch: &str,
            _target: &Path,
            _output: &(impl OutputSink + ?Sized),
        ) -> UpdaterResult<()> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("clone_git2:{url}:{branch}"));
            if let Some(error) = &self.git2_error {
                return Err(UpdaterError::Git(error.clone()));
            }
            Ok(())
        }

        /// Performs the update git2 operation.
        fn update_git2(
            &self,
            url: &str,
            branch: &str,
            _target: &Path,
            _expected_sha: Option<git2::Oid>,
            _output: &(impl OutputSink + ?Sized),
        ) -> UpdaterResult<()> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("update_git2:{url}:{branch}"));
            if let Some(error) = &self.local_error {
                return Err(UpdaterError::Local(error.clone()));
            }
            if let Some(error) = &self.git2_error {
                return Err(UpdaterError::Git(error.clone()));
            }
            Ok(())
        }

        /// Handles the local sha git2 workflow.
        fn local_sha_git2(&self, _target: &Path) -> UpdaterResult<String> {
            Ok("git2-sha".to_string())
        }
    }

    /// Handles the ranking detects stale url set and demotes failures workflow.
    #[test]
    fn ranking_detects_stale_url_set_and_demotes_failures() {
        let mut ranking = SourceRanking::from_urls(&["a".to_string(), "b".to_string()]);

        assert!(ranking.matches_urls(&["b".to_string(), "a".to_string()]));
        assert!(!ranking.matches_urls(&["a".to_string(), "c".to_string()]));

        ranking.demote_failed("a");
        assert_eq!(ranking.sources[0].order, -1);
        assert_eq!(ranking.active_sources()[0].url, "b");
    }

    /// Handles the benchmarks sources by duration and marks failures workflow.
    #[test]
    fn benchmarks_sources_by_duration_and_marks_failures() {
        let ranking = benchmark_sources(
            &[
                "https://slow.example".to_string(),
                "https://down.example".to_string(),
                "https://fast.example".to_string(),
            ],
            &Probe {
                ok: vec![
                    "https://slow.example".to_string(),
                    "https://fast.example".to_string(),
                ],
            },
        );

        assert_eq!(ranking.sources[0].url, "https://fast.example");
        assert_eq!(ranking.sources[1].url, "https://slow.example");
        assert_eq!(ranking.sources[2].order, -1);
    }

    /// Handles the benchmarks sources in parallel workflow.
    #[test]
    fn benchmarks_sources_in_parallel() {
        struct ParallelProbe {
            active: AtomicUsize,
            max_active: AtomicUsize,
        }

        impl SourceProbe for ParallelProbe {
            /// Handles the measure workflow.
            fn measure(&self, _url: &str) -> UpdaterResult<Duration> {
                let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
                self.max_active.fetch_max(active, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(30));
                self.active.fetch_sub(1, Ordering::SeqCst);
                Ok(Duration::from_millis(1))
            }
        }

        let probe = ParallelProbe {
            active: AtomicUsize::new(0),
            max_active: AtomicUsize::new(0),
        };
        let ranking =
            benchmark_sources(&["a".to_string(), "b".to_string(), "c".to_string()], &probe);

        assert_eq!(ranking.sources.len(), 3);
        assert!(probe.max_active.load(Ordering::SeqCst) > 1);
    }

    #[test]
    fn probe_errors_do_not_echo_git_credentials() {
        let reason = git_probe_reason(b"fatal: https://user:secret@example.org: undefined symbol");
        assert_eq!(reason, "git: shared library error");
        assert_eq!(git_probe_reason(b"private credentials"), "git: ls-remote failed");
        let line = probe_failure(
            "https://user:secret@example.org/repo?token=secret",
            &UpdaterError::Git(reason.into()),
        );
        assert!(line.contains("shared library error"));
        assert!(!line.contains("secret"));
    }

    #[test]
    fn git_http_probe_uses_smart_http_refs_endpoint() {
        assert_eq!(
            git_smart_http_probe_url("https://example.com/repo.git/"),
            "https://example.com/repo.git/info/refs?service=git-upload-pack"
        );
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn git_http_version_reads_the_branch_advertised_by_that_source() {
        let fixtures = [
            "# service=git-upload-pack\n".to_string(),
            format!("{} HEAD\0symref=HEAD:refs/heads/dev\n", "3".repeat(40)),
            format!("{} refs/heads/master\n", "4".repeat(40)),
        ];
        let mut advertisement = String::new();
        for line in fixtures {
            use std::fmt::Write;
            write!(advertisement, "{:04x}{line}", line.len() + 4).unwrap();
        }
        advertisement.push_str("0000");
        assert_eq!(
            advertised_git_ref(advertisement.as_bytes(), "refs/heads/master"),
            Some("4".repeat(40))
        );
        assert_eq!(
            advertised_git_ref(advertisement.as_bytes(), "refs/heads/dev"),
            None
        );
    }

    /// Handles the cpp branch mapping matches reference script workflow.
    #[test]
    fn cpp_branch_mapping_matches_reference_script() {
        assert_eq!(cpp_branch_for("windows", "x86_64").unwrap(), "windows-x64");
        assert_eq!(cpp_branch_for("linux", "x86_64").unwrap(), "linux-x64");
        assert_eq!(cpp_branch_for("macos", "aarch64").unwrap(), "macos-arm64");
        assert!(cpp_branch_for("windows", "aarch64").is_err());
    }

    #[test]
    fn main_repository_channels_include_cnb_mirrors() {
        assert!(
            repository_urls(RepositoryKind::Main, UpdateChannel::Stable)
                .iter()
                .any(|url| url
                    == "https://cnb.cool/BlueArchiveAutoScript/blue_arhchive_auto_script.git")
        );
        assert!(
            repository_urls(RepositoryKind::Main, UpdateChannel::Dev)
                .iter()
                .any(|url| url == "https://cnb.cool/kiramei/baas-dev.git")
        );
    }

    /// Handles the remove git index before hard reset workflow.
    #[test]
    fn remove_git_index_ignores_missing_index() {
        let dir = tempfile::tempdir().unwrap();
        let git_dir = dir.path().join(".git");
        fs::create_dir_all(&git_dir).unwrap();
        let index = git_dir.join("index");
        fs::write(&index, b"stale index").unwrap();

        remove_git_index(dir.path()).unwrap();
        assert!(!index.exists());
        remove_git_index(dir.path()).unwrap();
    }

    /// Performs the sync falls back from cli to git2 operation.
    #[test]
    fn sync_falls_back_from_cli_to_git2() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("repo");
        let ranking = dir.path().join("ranking.json");
        let url = repository_urls(RepositoryKind::Main, UpdateChannel::Stable)
            .into_iter()
            .next()
            .unwrap();
        save_ranking(
            &ranking,
            &SourceRanking::from_urls(&repository_urls(
                RepositoryKind::Main,
                UpdateChannel::Stable,
            )),
        )
        .unwrap();
        let git = MockGit::with_cli_failure_then_git2();
        let calls = Arc::clone(&git.calls);
        let manager = RepoManager::new(git);

        let result = manager
            .sync(
                &RepoSyncOptions {
                    kind: RepositoryKind::Main,
                    channel: UpdateChannel::Stable,
                    target_dir: target,
                    ranking_path: Some(ranking),
                    git_backend: GitBackend::Auto,
                    expected_sha: None,
                },
                &Probe {
                    ok: vec![url.clone()],
                },
                &crate::NoopOutput,
            )
            .unwrap();

        assert_eq!(result.status, UpdateStatus::Installed);
        assert_eq!(
            *calls.lock().unwrap(),
            vec![
                format!("clone_cli:{url}:master"),
                format!("clone_git2:{url}:master")
            ]
        );
    }

    /// Performs the sync skips update when remote sha matches local head operation.
    #[test]
    fn sync_skips_update_when_remote_sha_matches_local_head() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("repo");
        Repository::init(&target).unwrap();
        let ranking = dir.path().join("ranking.json");
        let urls = repository_urls(RepositoryKind::Main, UpdateChannel::Stable);
        let url = urls.first().unwrap().clone();
        save_ranking(&ranking, &SourceRanking::from_urls(&urls)).unwrap();
        let git = MockGit::up_to_date();
        let calls = Arc::clone(&git.calls);
        let manager = RepoManager::new(git);

        let result = manager
            .sync(
                &RepoSyncOptions {
                    kind: RepositoryKind::Main,
                    channel: UpdateChannel::Stable,
                    target_dir: target,
                    ranking_path: Some(ranking),
                    git_backend: GitBackend::Auto,
                    expected_sha: None,
                },
                &Probe { ok: vec![url] },
                &crate::NoopOutput,
            )
            .unwrap();

        assert_eq!(result.status, UpdateStatus::Skipped);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[test]
    fn real_cli_update_resets_files_and_retains_recovery_reflog() {
        if !RealGitExecutor.has_cli() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let source_dir = dir.path().join("source");
        let mut init = git2::RepositoryInitOptions::new();
        init.initial_head("master");
        let source = Repository::init_opts(&source_dir, &init).unwrap();
        let commit_file = |content: &str| {
            fs::write(source_dir.join("app.txt"), content).unwrap();
            let mut index = source.index().unwrap();
            index.add_path(Path::new("app.txt")).unwrap();
            index.write().unwrap();
            let tree_id = index.write_tree().unwrap();
            let tree = source.find_tree(tree_id).unwrap();
            let signature =
                git2::Signature::now("updater test", "updater@example.invalid").unwrap();
            let parent = source
                .head()
                .ok()
                .map(|head| head.peel_to_commit().unwrap());
            let parents = parent.iter().collect::<Vec<_>>();
            source
                .commit(
                    Some("HEAD"),
                    &signature,
                    &signature,
                    content,
                    &tree,
                    &parents,
                )
                .unwrap()
        };
        let initial = commit_file("initial");
        let target = dir.path().join("checkout");
        let url = source_dir.to_string_lossy().replace('\\', "/");
        RealGitExecutor.clone_cli(&url, "master", &target).unwrap();
        fs::write(target.join("app.txt"), "local change").unwrap();
        let updated = commit_file("updated");

        RealGitExecutor
            .update_cli(&url, "master", &target, None)
            .unwrap();

        assert_eq!(
            fs::read_to_string(target.join("app.txt")).unwrap(),
            "updated"
        );
        assert_eq!(
            RealGitExecutor.local_sha_cli(&target).unwrap(),
            updated.to_string()
        );
        let checkout = Repository::open(&target).unwrap();
        let reflog = checkout.reflog("HEAD").unwrap();
        assert!((0..reflog.len()).any(|index| reflog.get(index).unwrap().id_old() == initial));
    }

    struct LocalDelivery {
        _dir: tempfile::TempDir,
        canonical: PathBuf,
        mirror: PathBuf,
        target: PathBuf,
    }

    /// Serves real smart HTTP Git requests without Git for Windows'
    /// intermittent git-daemon socket resets. Shallow fetches still run
    /// through libgit2 and the real upload-pack protocol.
    struct LocalGitServer {
        url: String,
        stop: Arc<std::sync::atomic::AtomicBool>,
        worker: Option<thread::JoinHandle<()>>,
    }

    impl Drop for LocalGitServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }

    impl LocalGitServer {
        fn start(root: &Path) -> Self {
            use std::io::ErrorKind;
            use std::net::TcpListener;

            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let url = format!("http://{}/mirror", listener.local_addr().unwrap());
            listener.set_nonblocking(true).unwrap();
            let root = root.to_path_buf();
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let worker_stop = Arc::clone(&stop);
            let worker = thread::spawn(move || {
                while !worker_stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((connection, _)) => {
                            if let Err(error) = serve_git_http(&root, connection) {
                                eprintln!("Git HTTP fixture: {error}");
                            }
                        }
                        Err(error) if error.kind() == ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(10));
                        }
                        Err(error) => panic!("Git HTTP fixture listener: {error}"),
                    }
                }
            });
            Self {
                url,
                stop,
                worker: Some(worker),
            }
        }
    }

    fn serve_git_http(root: &Path, connection: std::net::TcpStream) -> std::io::Result<()> {
        use std::io::{BufRead, BufReader, Write};
        use std::process::Stdio;

        connection.set_nonblocking(false)?;
        connection.set_read_timeout(Some(Duration::from_secs(10)))?;
        connection.set_write_timeout(Some(Duration::from_secs(10)))?;
        let mut reader = BufReader::new(connection);
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let request = line.clone();
        let mut parts = request.split_whitespace();
        let method = parts.next().unwrap_or_default();
        let url = parts.next().unwrap_or_default();
        let (path, query) = url.split_once('?').unwrap_or((url, ""));
        let mut headers = std::collections::HashMap::new();
        loop {
            line.clear();
            if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
                break;
            }
            if let Some((field, value)) = line.split_once(':') {
                headers.insert(field.to_ascii_lowercase(), value.trim().to_owned());
            }
        }
        let header = |name| headers.get(name).map(String::as_str).unwrap_or_default();
        if header("expect").eq_ignore_ascii_case("100-continue") {
            reader
                .get_mut()
                .write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
        }
        let body = read_git_http_body(
            &mut reader,
            header("content-length"),
            header("transfer-encoding").eq_ignore_ascii_case("chunked"),
        )?;

        let mut command = Command::new("git");
        hide_command_window(&mut command);
        let mut child = command
            .arg("http-backend")
            .env("GIT_PROJECT_ROOT", root)
            .env("GIT_HTTP_EXPORT_ALL", "1")
            .env("PATH_INFO", path)
            .env("QUERY_STRING", query)
            .env("REQUEST_METHOD", method)
            .env("CONTENT_TYPE", header("content-type"))
            .env("CONTENT_LENGTH", body.len().to_string())
            .env("HTTP_GIT_PROTOCOL", header("git-protocol"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let write_result = child.stdin.take().unwrap().write_all(&body);
        let output = child.wait_with_output()?;
        if !output.status.success() {
            return Err(std::io::Error::other(
                String::from_utf8_lossy(&output.stderr).into_owned(),
            ));
        }
        write_result?;
        write_git_http_response(&mut reader.into_inner(), &output.stdout)
    }

    fn write_git_http_response(
        mut connection: impl std::io::Write,
        cgi: &[u8],
    ) -> std::io::Result<()> {
        let (header_end, body_start) = cgi
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .map(|index| (index, index + 4))
            .or_else(|| {
                cgi.windows(2)
                    .position(|window| window == b"\n\n")
                    .map(|index| (index, index + 2))
            })
            .ok_or_else(|| std::io::Error::other("Git http-backend did not return CGI headers"))?;
        let headers = std::str::from_utf8(&cgi[..header_end]).map_err(std::io::Error::other)?;
        let mut status = "200 OK";
        let mut response_headers = Vec::new();
        for line in headers.lines() {
            if let Some((name, value)) = line.split_once(": ") {
                if name.eq_ignore_ascii_case("Status") {
                    status = value;
                } else if !name.eq_ignore_ascii_case("Content-Length") {
                    response_headers.push(line);
                }
            }
        }
        let bytes = &cgi[body_start..];
        write!(
            connection,
            "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n",
            bytes.len()
        )?;
        for header in response_headers {
            write!(connection, "{header}\r\n")?;
        }
        connection.write_all(b"\r\n")?;
        connection.write_all(bytes)
    }

    fn read_git_http_body(
        reader: &mut impl std::io::BufRead,
        content_length: &str,
        chunked: bool,
    ) -> std::io::Result<Vec<u8>> {
        const MAX_TEST_REQUEST_BYTES: usize = 8 * 1024 * 1024;
        let mut body = Vec::new();
        if !chunked {
            let size = if content_length.is_empty() {
                0
            } else {
                content_length
                    .parse::<usize>()
                    .map_err(std::io::Error::other)?
            };
            if size > MAX_TEST_REQUEST_BYTES {
                return Err(std::io::Error::other(
                    "Git fixture request exceeded its size limit",
                ));
            }
            body.resize(size, 0);
            reader.read_exact(&mut body)?;
            return Ok(body);
        }

        let mut line = String::new();
        loop {
            line.clear();
            reader.read_line(&mut line)?;
            let size = usize::from_str_radix(line.split(';').next().unwrap_or_default().trim(), 16)
                .map_err(std::io::Error::other)?;
            if size == 0 {
                return Ok(body);
            }
            let start = body.len();
            let total = start
                .checked_add(size)
                .filter(|&bytes| bytes <= MAX_TEST_REQUEST_BYTES)
                .ok_or_else(|| {
                    std::io::Error::other("Git fixture request exceeded its size limit")
                })?;
            body.resize(total, 0);
            reader.read_exact(&mut body[start..])?;
            reader.read_exact(&mut [0; 2])?;
        }
    }

    impl LocalDelivery {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let canonical = dir.path().join("canonical");
            let mut init = git2::RepositoryInitOptions::new();
            init.initial_head("master");
            Repository::init_opts(&canonical, &init).unwrap();
            Self {
                canonical,
                mirror: dir.path().join("mirror"),
                target: dir.path().join("checkout"),
                _dir: dir,
            }
        }

        fn commit(&self, text: &str) -> git2::Oid {
            let repo = Repository::open(&self.canonical).unwrap();
            fs::write(self.canonical.join("app.txt"), text).unwrap();
            let mut index = repo.index().unwrap();
            index.add_path(Path::new("app.txt")).unwrap();
            index.write().unwrap();
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let signature = git2::Signature::now("offline test", "test@example.invalid").unwrap();
            let parent = repo.head().ok().map(|head| head.peel_to_commit().unwrap());
            repo.commit(
                Some("HEAD"),
                &signature,
                &signature,
                text,
                &tree,
                &parent.iter().collect::<Vec<_>>(),
            )
            .unwrap()
        }

        fn url(path: &Path) -> String {
            let normalized = path.to_string_lossy().replace('\\', "/");
            if cfg!(windows) {
                format!("file:///{normalized}")
            } else {
                format!("file://{normalized}")
            }
        }

        fn clone_target(&self) {
            RealGitExecutor
                .clone_cli(&Self::url(&self.canonical), "master", &self.target)
                .unwrap();
        }

        fn clone_mirror(&self, tip: git2::Oid) {
            let repo = Repository::clone(&Self::url(&self.canonical), &self.mirror).unwrap();
            repo.find_reference("refs/heads/master")
                .unwrap()
                .set_target(tip, "offline mirror tip")
                .unwrap();
        }

        fn guard(&self, source: &Path, requested_ref: &str) -> GitUpdateGuard {
            let canonical = Self::url(&self.canonical);
            let mirror = Self::url(&self.mirror);
            GitUpdateGuard::capture_delivery(
                &Self::url(source),
                requested_ref,
                &self.target,
                &canonical,
                &[&canonical, &mirror],
            )
            .unwrap()
        }

        fn head(&self) -> git2::Oid {
            Repository::open(&self.target)
                .unwrap()
                .head()
                .unwrap()
                .peel_to_commit()
                .unwrap()
                .id()
        }
    }

    #[test]
    fn checked_update_rejects_same_tip_mirror_before_installing_the_expected_commit() {
        if !RealGitExecutor.has_cli() {
            return;
        }
        for backend in [GitBackend::GitCli, GitBackend::Git2] {
            let fixture = LocalDelivery::new();
            let installed = fixture.commit("installed");
            fixture.clone_target();
            let checked = fixture.commit("checked by the client");
            fixture.clone_mirror(installed);
            let daemon =
                (backend == GitBackend::Git2).then(|| LocalGitServer::start(fixture._dir.path()));
            let stale_url = daemon.as_ref().map_or_else(
                || LocalDelivery::url(&fixture.mirror),
                |daemon| daemon.url.clone(),
            );
            let options = RepoSyncOptions {
                kind: RepositoryKind::Main,
                channel: crate::UpdateChannel::Stable,
                target_dir: fixture.target.clone(),
                ranking_path: None,
                git_backend: backend,
                expected_sha: Some(checked),
            };
            let manager = RepoManager::new(RealGitExecutor);
            let stale = manager.sync_from(&options, &stale_url, &crate::NoopOutput);
            assert!(matches!(stale, Err(UpdaterError::VersionUnavailable(_))));
            assert_eq!(fixture.head(), installed);

            let matching_url = daemon.as_ref().map_or_else(
                || LocalDelivery::url(&fixture.canonical),
                |daemon| format!("{}/canonical", daemon.url.trim_end_matches("/mirror")),
            );
            let result = manager
                .sync_from(&options, &matching_url, &crate::NoopOutput)
                .unwrap();
            assert_eq!(result.status, UpdateStatus::Updated);
            assert_eq!(result.source_url, matching_url);
            assert_eq!(fixture.head(), checked);
        }
    }

    #[test]
    fn stale_mirror_cannot_downgrade_cli_or_git2_or_retry_after_origin_rewrite() {
        if !RealGitExecutor.has_cli() {
            return;
        }
        for git2 in [false, true] {
            let fixture = LocalDelivery::new();
            let old = fixture.commit("old");
            let installed = fixture.commit("installed");
            fixture.clone_target();
            fixture.clone_mirror(old);
            let daemon = git2.then(|| LocalGitServer::start(fixture._dir.path()));
            let url = daemon.as_ref().map_or_else(
                || LocalDelivery::url(&fixture.mirror),
                |daemon| daemon.url.clone(),
            );
            let canonical = LocalDelivery::url(&fixture.canonical);
            let guard = GitUpdateGuard::capture_delivery(
                &url,
                "master",
                &fixture.target,
                &canonical,
                &[&canonical, &url],
            )
            .unwrap();
            let result = if git2 {
                RealGitExecutor.update_git2_guarded(
                    &url,
                    "master",
                    &fixture.target,
                    &crate::NoopOutput,
                    &guard,
                )
            } else {
                RealGitExecutor.update_cli_guarded(&url, "master", &fixture.target, &guard)
            };
            let error = result.unwrap_err();
            assert!(
                error.message().contains("stale mirror rejected"),
                "{}",
                error.message()
            );
            assert_eq!(fixture.head(), installed);
            assert_eq!(
                fs::read_to_string(fixture.target.join("app.txt")).unwrap(),
                "installed"
            );
            // set-url already changed origin, but it must not erase the original identity.
            let retry = GitUpdateGuard::capture_delivery(
                &url,
                "master",
                &fixture.target,
                &canonical,
                &[&canonical, &url],
            )
            .unwrap();
            assert!(
                retry
                    .require_target(&fixture.target)
                    .unwrap_err()
                    .message()
                    .contains("stale mirror rejected")
            );
            assert_eq!(
                Repository::open(&fixture.target)
                    .unwrap()
                    .config()
                    .unwrap()
                    .get_string(DELIVERY_REF)
                    .unwrap(),
                "master"
            );
        }
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn version_check_skips_a_known_older_tip_in_a_shallow_checkout() {
        if !RealGitExecutor.has_cli() {
            return;
        }
        let fixture = LocalDelivery::new();
        let old = fixture.commit("old").to_string();
        let installed = fixture.commit("installed").to_string();
        fixture.clone_target();
        let newer = fixture.commit("newer").to_string();
        let source =
            crate::backend_source::BackendSource::parse(UpdateChannel::Stable, "gitee").unwrap();
        let available =
            |remote: &str| source.update_available(&fixture.target, Some(&installed), remote);
        assert!(!available(&old));
        assert!(!available(&installed));
        assert!(available(&newer));
    }

    #[test]
    fn fresh_mirror_advances_shallow_checkout_after_bounded_deepen() {
        if !RealGitExecutor.has_cli() {
            return;
        }
        for git2 in [false, true] {
            let fixture = LocalDelivery::new();
            fixture.commit("base");
            let installed = fixture.commit("installed");
            fixture.clone_target();
            fixture.commit("intermediate");
            let newest = fixture.commit("newest");
            fixture.clone_mirror(newest);
            let daemon = git2.then(|| LocalGitServer::start(fixture._dir.path()));
            let url = daemon.as_ref().map_or_else(
                || LocalDelivery::url(&fixture.mirror),
                |daemon| daemon.url.clone(),
            );
            let canonical = LocalDelivery::url(&fixture.canonical);
            let guard = GitUpdateGuard::capture_delivery(
                &url,
                "master",
                &fixture.target,
                &canonical,
                &[&canonical, &url],
            )
            .unwrap();
            assert_eq!(guard.previous, installed);
            let result = if git2 {
                RealGitExecutor.update_git2_guarded(
                    &url,
                    "master",
                    &fixture.target,
                    &crate::NoopOutput,
                    &guard,
                )
            } else {
                RealGitExecutor.update_cli_guarded(&url, "master", &fixture.target, &guard)
            };
            result.unwrap();
            assert_eq!(fixture.head(), newest);
        }
    }

    #[test]
    fn explicit_ref_change_allows_rollback_then_protects_that_ref() {
        if !RealGitExecutor.has_cli() {
            return;
        }
        let fixture = LocalDelivery::new();
        let oldest = fixture.commit("oldest");
        let release = fixture.commit("release");
        fixture.commit("installed");
        fixture.clone_target();
        fixture.clone_mirror(release);
        let mirror = Repository::open(&fixture.mirror).unwrap();
        mirror
            .reference("refs/heads/release", release, true, "explicit ref")
            .unwrap();
        let guard = fixture.guard(&fixture.mirror, "release");
        RealGitExecutor
            .update_cli_guarded(
                &LocalDelivery::url(&fixture.mirror),
                "release",
                &fixture.target,
                &guard,
            )
            .unwrap();
        assert_eq!(fixture.head(), release);
        mirror
            .find_reference("refs/heads/release")
            .unwrap()
            .set_target(oldest, "stale release")
            .unwrap();
        let guard = fixture.guard(&fixture.mirror, "release");
        let error = RealGitExecutor
            .update_cli_guarded(
                &LocalDelivery::url(&fixture.mirror),
                "release",
                &fixture.target,
                &guard,
            )
            .unwrap_err();
        assert!(error.message().contains("stale mirror rejected"));
        assert_eq!(fixture.head(), release);
    }

    #[test]
    fn explicit_channel_change_and_canonical_rewind_keep_rollback_semantics() {
        if !RealGitExecutor.has_cli() {
            return;
        }
        let fixture = LocalDelivery::new();
        let old = fixture.commit("old");
        let installed = fixture.commit("installed");
        fixture.clone_target();
        fixture.clone_mirror(old);
        let canonical = LocalDelivery::url(&fixture.canonical);
        let mirror = LocalDelivery::url(&fixture.mirror);
        // Changing delivery repository is deliberate even though both use master.
        let changed = GitUpdateGuard::capture_delivery(
            &mirror,
            "master",
            &fixture.target,
            "file:///different-channel",
            &[&mirror],
        )
        .unwrap();
        RealGitExecutor
            .update_cli_guarded(&mirror, "master", &fixture.target, &changed)
            .unwrap();
        assert_eq!(fixture.head(), old);
        // The real canonical source remains authoritative for a same-ref rewind.
        let target_repo = Repository::open(&fixture.target).unwrap();
        target_repo
            .reset(
                &target_repo.find_object(installed, None).unwrap(),
                git2::ResetType::Hard,
                None,
            )
            .unwrap();
        let mut config = target_repo.config().unwrap();
        config
            .set_str(DELIVERY_REPOSITORY, &normalized_repository_url(&canonical))
            .unwrap();
        config.set_str(DELIVERY_REF, "master").unwrap();
        let repo = Repository::open(&fixture.canonical).unwrap();
        repo.find_reference("refs/heads/master")
            .unwrap()
            .set_target(old, "upstream rewind")
            .unwrap();
        let guard = GitUpdateGuard::capture_delivery(
            &canonical,
            "master",
            &fixture.target,
            &canonical,
            &[&canonical, &mirror],
        )
        .unwrap();
        assert_eq!(guard.previous, installed);
        assert!(!guard.protect_head);
        RealGitExecutor
            .update_cli_guarded(&canonical, "master", &fixture.target, &guard)
            .unwrap();
        assert_eq!(fixture.head(), old);
    }

    #[test]
    fn cancelled_cli_does_not_fallback_demote_or_probe_again() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("checkout");
        Repository::init(&target).unwrap();
        let ranking_path = dir.path().join("ranking.json");
        let urls = repository_urls(RepositoryKind::Main, UpdateChannel::Dev);
        let mut ranking = SourceRanking::from_urls(&urls);
        ranking.promote_success(&urls[1]);
        save_ranking(&ranking_path, &ranking).unwrap();
        let git = MockGit {
            has_cli: true,
            remote_sha: "different".to_string(),
            cli_results: Mutex::new(VecDeque::from([Err(UpdaterError::Cancelled)])),
            ..MockGit::default()
        };
        let calls = Arc::clone(&git.calls);
        let error = RepoManager::new(git)
            .sync(
                &RepoSyncOptions {
                    kind: RepositoryKind::Main,
                    channel: UpdateChannel::Dev,
                    target_dir: target,
                    ranking_path: Some(ranking_path.clone()),
                    git_backend: GitBackend::Auto,
                    expected_sha: None,
                },
                &Probe { ok: vec![] },
                &crate::NoopOutput,
            )
            .unwrap_err();
        assert!(matches!(error, UpdaterError::Cancelled));
        assert_eq!(
            *calls.lock().unwrap(),
            vec![format!("update_cli:{}:master", urls[1])]
        );
        let saved: SourceRanking =
            serde_json::from_slice(&fs::read(&ranking_path).unwrap()).unwrap();
        assert_eq!(saved, ranking);
    }

    #[test]
    fn canonical_matching_is_exact_and_not_a_proxy_substring() {
        assert_eq!(
            normalized_repository_url("https://github.com/Kiramei/baas-dev.git/"),
            normalized_repository_url(constants::MAIN_REPO_SRC_DEV.main)
        );
        assert_ne!(
            normalized_repository_url(constants::MAIN_REPO_SRC_DEV.main),
            normalized_repository_url(constants::MAIN_REPO_SRC_DEV.proxy[4])
        );
    }

    #[test]
    fn legacy_mirror_origin_uses_configured_delivery_group_before_rewrite() {
        if !RealGitExecutor.has_cli() {
            return;
        }
        let fixture = LocalDelivery::new();
        fixture.commit("installed");
        fixture.clone_target();
        let repo = Repository::open(&fixture.target).unwrap();
        repo.remote_set_url("origin", constants::MAIN_REPO_SRC_DEV.proxy[1])
            .unwrap();
        let guard = GitUpdateGuard::capture(
            constants::MAIN_REPO_SRC_DEV.proxy[0],
            "master",
            &fixture.target,
        )
        .unwrap();
        assert!(guard.protect_head);
        assert_eq!(
            guard.repository,
            normalized_repository_url(constants::MAIN_REPO_SRC_DEV.main)
        );
        let config = repo.config().unwrap();
        assert_eq!(
            config.get_string(DELIVERY_REPOSITORY).unwrap(),
            guard.repository
        );
        assert_eq!(config.get_string(DELIVERY_REF).unwrap(), "master");
        let changed_channel =
            GitUpdateGuard::capture(constants::MAIN_REPO_SRC.proxy[1], "master", &fixture.target)
                .unwrap();
        assert!(!changed_channel.protect_head);
        // A failed attempt in the other channel must leave the installed identity intact.
        repo.remote_set_url("origin", constants::MAIN_REPO_SRC.proxy[1])
            .unwrap();
        let retry = GitUpdateGuard::capture(
            constants::MAIN_REPO_SRC_DEV.proxy[0],
            "master",
            &fixture.target,
        )
        .unwrap();
        assert!(retry.protect_head);
        let canonical =
            GitUpdateGuard::capture(constants::MAIN_REPO_SRC_DEV.main, "master", &fixture.target)
                .unwrap();
        assert!(!canonical.protect_head);
    }

    #[test]
    fn same_tip_channel_or_ref_skip_records_identity_before_next_stale_mirror() {
        if !RealGitExecutor.has_cli() {
            return;
        }
        for change_ref in [false, true] {
            let fixture = LocalDelivery::new();
            let old = fixture.commit("old");
            let installed = fixture.commit("installed");
            fixture.clone_target();
            fixture.clone_mirror(old);
            let previous_url = if change_ref {
                constants::MAIN_REPO_SRC_DEV.proxy[1]
            } else {
                constants::MAIN_REPO_SRC.proxy[1]
            };
            RealGitExecutor
                .record_delivery(previous_url, "master", &fixture.target)
                .unwrap();
            let requested_ref = if change_ref { "release" } else { "master" };
            let selected_url = constants::MAIN_REPO_SRC_DEV.proxy[1];
            let mut mock = MockGit::up_to_date();
            mock.record_real_delivery = true;
            let result = RepoManager::new(mock)
                .sync_source_once(
                    &RepoSyncOptions {
                        kind: RepositoryKind::Main,
                        channel: crate::UpdateChannel::Dev,
                        target_dir: fixture.target.clone(),
                        ranking_path: None,
                        git_backend: GitBackend::Auto,
                        expected_sha: None,
                    },
                    selected_url,
                    requested_ref,
                    true,
                    &crate::NoopOutput,
                )
                .unwrap();
            assert_eq!(result.status, UpdateStatus::Skipped);
            let guard = GitUpdateGuard::capture(
                constants::MAIN_REPO_SRC_DEV.proxy[0],
                requested_ref,
                &fixture.target,
            )
            .unwrap();
            assert!(guard.protect_head);
            assert_eq!(guard.previous, installed);
            let mirror = Repository::open(&fixture.mirror).unwrap();
            mirror
                .reference(
                    &format!("refs/heads/{requested_ref}"),
                    old,
                    true,
                    "stale delivery",
                )
                .unwrap();
            let error = RealGitExecutor
                .update_cli_guarded(
                    &LocalDelivery::url(&fixture.mirror),
                    requested_ref,
                    &fixture.target,
                    &guard,
                )
                .unwrap_err();
            assert!(error.message().contains("stale mirror rejected"));
            assert_eq!(fixture.head(), installed);
        }
    }

    /// Performs the sync with git2 uses ranked sources operation.
    #[test]
    fn sync_with_git2_uses_ranked_sources() {
        #[derive(Clone)]
        struct FastSourceProbe {
            fast_url: String,
        }

        impl SourceProbe for FastSourceProbe {
            /// Handles the measure workflow.
            fn measure(&self, url: &str) -> UpdaterResult<Duration> {
                if url == self.fast_url {
                    std::thread::sleep(Duration::from_millis(1));
                    Ok(Duration::from_millis(1))
                } else {
                    std::thread::sleep(Duration::from_millis(50));
                    Ok(Duration::from_millis(50))
                }
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("repo");
        let ranking = dir.path().join("ranking.json");
        let urls = repository_urls(RepositoryKind::Main, UpdateChannel::Stable);
        let fast_url = urls[1].clone();
        let git = MockGit::default();
        let calls = Arc::clone(&git.calls);
        let manager = RepoManager::new(git);

        let result = manager
            .sync(
                &RepoSyncOptions {
                    kind: RepositoryKind::Main,
                    channel: UpdateChannel::Stable,
                    target_dir: target,
                    ranking_path: Some(ranking),
                    git_backend: GitBackend::Git2,
                    expected_sha: None,
                },
                &FastSourceProbe {
                    fast_url: fast_url.clone(),
                },
                &crate::NoopOutput,
            )
            .unwrap();

        assert_eq!(result.source_url, fast_url);
        assert_eq!(
            *calls.lock().unwrap(),
            vec![format!("clone_git2:{fast_url}:master")]
        );
    }

    #[test]
    fn unreadable_checkout_never_becomes_a_clone_target() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("BAAS Tauri");
        Repository::init(&root).unwrap();
        let files = [
            ".app_storage.json",
            "config/1/profile.json",
            "setup.toml",
            ".venv/pyvenv.cfg",
            ".baas-updater/state",
            "custom.txt",
        ];
        for name in files {
            let file = root.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, name).unwrap();
        }
        fs::write(root.join(".git/config"), "[core\n").unwrap();
        assert!(Repository::open(&root).is_err());

        let git = MockGit::default();
        let calls = Arc::clone(&git.calls);
        let manager = RepoManager::new(git);
        let options = RepoSyncOptions {
            kind: RepositoryKind::Main,
            channel: UpdateChannel::Stable,
            target_dir: root.clone(),
            ranking_path: Some(dir.path().join("ranking.json")),
            git_backend: GitBackend::Auto,
            expected_sha: None,
        };
        let error = manager
            .sync(&options, &Probe { ok: vec![] }, &crate::NoopOutput)
            .unwrap_err();
        assert!(matches!(error, UpdaterError::Local(_)));
        assert!(error.message().contains(&root.display().to_string()));
        #[cfg(not(target_os = "android"))]
        assert!(matches!(
            manager.sync_from(&options, "unused", &crate::NoopOutput),
            Err(UpdaterError::Local(_))
        ));
        assert!(calls.lock().unwrap().is_empty());
        assert!(!options.ranking_path.unwrap().exists());
        assert_eq!(
            fs::read_to_string(root.join(".git/config")).unwrap(),
            "[core\n"
        );
        for name in files {
            assert_eq!(fs::read_to_string(root.join(name)).unwrap(), name);
        }
    }

    #[test]
    fn rejects_relative_paths_and_unowned_staging_directories() {
        let dir = tempfile::tempdir().unwrap();
        let old_stage = dir.path().join("tmp/main-repo");
        fs::create_dir_all(&old_stage).unwrap();
        fs::write(old_stage.join("user.txt"), "keep").unwrap();
        for path in [Path::new("."), Path::new("relative"), old_stage.as_path()] {
            assert!(matches!(
                prepare_repository_target(path, GitBackend::Auto, &RealGitExecutor),
                Err(UpdaterError::Local(_))
            ));
        }
        assert_eq!(
            fs::read_to_string(old_stage.join("user.txt")).unwrap(),
            "keep"
        );
    }

    #[test]
    #[cfg(not(target_os = "android"))]
    fn cli_only_checkout_can_skip_but_never_reset_or_reclone() {
        if !RealGitExecutor.has_cli() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("BAAS Tauri");
        fs::create_dir_all(target.join("config")).unwrap();
        // Older Git releases do not implement reftable.
        if run_git(
            &["init", "-b", "master", "--ref-format=reftable"],
            Some(&target),
        )
        .is_err()
        {
            return;
        }
        run_git(
            &[
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "--allow-empty",
                "-m",
                "installed",
            ],
            Some(&target),
        )
        .unwrap();
        run_git(&["fsck", "--full"], Some(&target)).unwrap();
        fs::write(target.join("config/profile"), "keep").unwrap();
        let sha = RealGitExecutor.local_sha_cli(&target).unwrap();
        assert_eq!(
            crate::backend_source::installed_version(&target, "stale"),
            Some(sha.clone())
        );
        let options = RepoSyncOptions {
            kind: RepositoryKind::Main,
            channel: UpdateChannel::Stable,
            target_dir: target.clone(),
            ranking_path: None,
            git_backend: GitBackend::Auto,
            expected_sha: None,
        };
        let manager = RepoManager::new(RealGitExecutor);
        let url = target.to_string_lossy().replace('\\', "/");
        let result = manager
            .sync_from(&options, &url, &crate::NoopOutput)
            .unwrap();
        assert_eq!(result.status, UpdateStatus::Skipped);
        assert_eq!(result.sha, sha);
        if Repository::open(&target).is_err() {
            let mismatch = RepoSyncOptions {
                expected_sha: Some(git2::Oid::ZERO_SHA1),
                ..options
            };
            assert!(matches!(
                manager.sync_from(&mismatch, &url, &crate::NoopOutput),
                Err(UpdaterError::Local(_))
            ));
        }
        assert_eq!(RealGitExecutor.local_sha_cli(&target).unwrap(), sha);
        assert_eq!(
            fs::read_to_string(target.join("config/profile")).unwrap(),
            "keep"
        );
    }

    #[test]
    #[cfg(not(target_os = "android"))]
    fn wrong_version_only_discards_the_fresh_clone() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("main-repo");
        fs::write(dir.path().join("user.txt"), "keep").unwrap();
        let options = RepoSyncOptions {
            kind: RepositoryKind::Main,
            channel: UpdateChannel::Stable,
            target_dir: target.clone(),
            ranking_path: None,
            git_backend: GitBackend::Git2,
            expected_sha: Some(git2::Oid::ZERO_SHA1),
        };
        let error = RepoManager::new(MockGit::default())
            .sync_from(&options, "unused", &crate::NoopOutput)
            .unwrap_err();
        assert!(matches!(error, UpdaterError::VersionUnavailable(_)));
        assert!(!target.exists());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        assert_eq!(
            fs::read_to_string(dir.path().join("user.txt")).unwrap(),
            "keep"
        );
    }

    /// Handles the git2 only failure preserves git2 error without rebenchmarking workflow.
    #[test]
    fn git2_failure_exhausts_three_cycles_and_preserves_last_error() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("repo");
        let urls = repository_urls(RepositoryKind::Main, UpdateChannel::Stable);
        let tls_error = "there is no TLS stream available; class=Ssl (16)";
        let git = MockGit::git2_failure(tls_error);
        let manager = RepoManager::new(git);

        let error = manager
            .sync(
                &RepoSyncOptions {
                    kind: RepositoryKind::Main,
                    channel: UpdateChannel::Stable,
                    target_dir: target,
                    ranking_path: None,
                    git_backend: GitBackend::Git2,
                    expected_sha: None,
                },
                &Probe { ok: urls },
                &crate::NoopOutput,
            )
            .unwrap_err();

        let message = error.message();
        assert!(message.contains("failed after 3 complete cycles"));
        assert!(message.contains(tls_error));
    }

    /// A local working-tree condition (locked file, permission, stale lock)
    /// must not demote repository sources: the same source is retried a
    /// bounded number of times and the original error is preserved.
    #[test]
    fn sync_local_error_retries_same_source_without_demoting() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("repo");
        Repository::init(&target).unwrap();
        let ranking = dir.path().join("ranking.json");
        let urls = repository_urls(RepositoryKind::Cpp, UpdateChannel::Stable);
        save_ranking(&ranking, &SourceRanking::from_urls(&urls)).unwrap();
        let locked = "could not remove 'C:/installed/core/ocr/baas_ocr_client/bin/BAAS_ocr_server.exe': 拒绝访问。";
        let git = MockGit::with_local_error(locked);
        let calls = Arc::clone(&git.calls);
        let manager = RepoManager::new(git);

        let error = manager
            .sync(
                &RepoSyncOptions {
                    kind: RepositoryKind::Cpp,
                    channel: UpdateChannel::Stable,
                    target_dir: target,
                    ranking_path: Some(ranking.clone()),
                    git_backend: GitBackend::Git2,
                    expected_sha: None,
                },
                &Probe { ok: urls.clone() },
                &crate::NoopOutput,
            )
            .unwrap_err();

        // The local error is preserved instead of being wrapped as network.
        assert!(matches!(error, UpdaterError::Local(_)));
        assert!(error.message().contains("BAAS_ocr_server.exe"));
        assert!(error.message().contains("拒绝访问"));
        // The same source was retried the bounded number of times.
        let recorded = calls.lock().unwrap().clone();
        assert_eq!(recorded.len(), usize::from(MAX_LOCAL_UPDATE_RETRIES) + 1);
        assert!(recorded.iter().all(|call| *call == recorded[0]));
        // No mirror was demoted: every configured source stayed active.
        let persisted: SourceRanking =
            serde_json::from_str(&fs::read_to_string(&ranking).unwrap()).unwrap();
        assert!(!persisted.all_disabled());
        assert_eq!(persisted.active_sources().len(), urls.len());
    }

    /// Repository source failures still demote the failed source and move on
    /// to the next one; local-error handling must not weaken mirror failover.
    #[test]
    fn sync_source_failure_still_falls_back_to_next_source() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("repo");
        let ranking = dir.path().join("ranking.json");
        let urls = repository_urls(RepositoryKind::Main, UpdateChannel::Stable);
        save_ranking(&ranking, &SourceRanking::from_urls(&urls)).unwrap();
        let mut cli_results = VecDeque::new();
        cli_results.push_back(Err(UpdaterError::Git("fetch failed".to_string())));
        let git = MockGit {
            has_cli: true,
            remote_sha: "remote-sha".to_string(),
            cli_results: Mutex::new(cli_results),
            git2_error: None,
            local_error: None,
            calls: Arc::new(Mutex::new(Vec::new())),
            record_real_delivery: false,
        };
        let calls = Arc::clone(&git.calls);
        let manager = RepoManager::new(git);

        let result = manager
            .sync(
                &RepoSyncOptions {
                    kind: RepositoryKind::Main,
                    channel: UpdateChannel::Stable,
                    target_dir: target,
                    ranking_path: Some(ranking.clone()),
                    git_backend: GitBackend::GitCli,
                    expected_sha: None,
                },
                &Probe { ok: urls.clone() },
                &crate::NoopOutput,
            )
            .unwrap();

        assert_eq!(result.status, UpdateStatus::Installed);
        let recorded = calls.lock().unwrap().clone();
        assert_eq!(recorded.len(), 2);
        let failed_url = recorded[0]
            .rsplit_once(':')
            .map(|(prefix, _)| prefix)
            .and_then(|prefix| prefix.strip_prefix("clone_cli:"))
            .expect("clone call records the source url")
            .to_string();
        assert_ne!(recorded[1], recorded[0]);
        // The failed source was demoted and the succeeded source preferred.
        let persisted: SourceRanking =
            serde_json::from_str(&fs::read_to_string(&ranking).unwrap()).unwrap();
        let failed = persisted
            .sources
            .iter()
            .find(|source| source.url == failed_url)
            .expect("failed source remains in the ranking");
        assert_eq!(failed.order, -1);
        assert_eq!(
            persisted.preferred_url.as_deref(),
            Some(result.source_url.as_str())
        );
    }

    /// Auto mode must not burn a git2 fallback on a local condition: the
    /// same source is retried through the CLI instead, and no mirror is
    /// demoted.
    #[test]
    fn sync_auto_mode_local_error_skips_git2_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("repo");
        Repository::init(&target).unwrap();
        let ranking = dir.path().join("ranking.json");
        let urls = repository_urls(RepositoryKind::Cpp, UpdateChannel::Stable);
        save_ranking(&ranking, &SourceRanking::from_urls(&urls)).unwrap();
        let mut cli_results = VecDeque::new();
        cli_results.push_back(Err(UpdaterError::Local(
            "could not remove 'C:/installed/core/ocr/baas_ocr_client/bin/BAAS_ocr_server.exe': 拒绝访问。"
                .to_string(),
        )));
        let git = MockGit {
            has_cli: true,
            remote_sha: "remote-sha".to_string(),
            cli_results: Mutex::new(cli_results),
            git2_error: None,
            local_error: None,
            calls: Arc::new(Mutex::new(Vec::new())),
            record_real_delivery: false,
        };
        let calls = Arc::clone(&git.calls);
        let manager = RepoManager::new(git);

        let result = manager
            .sync(
                &RepoSyncOptions {
                    kind: RepositoryKind::Cpp,
                    channel: UpdateChannel::Stable,
                    target_dir: target,
                    ranking_path: Some(ranking),
                    git_backend: GitBackend::Auto,
                    expected_sha: None,
                },
                &Probe { ok: urls },
                &crate::NoopOutput,
            )
            .unwrap();

        // The Local error was retried on the same source through the CLI,
        // never demoted, and never burned a git2 attempt.
        let recorded = calls.lock().unwrap().clone();
        assert_eq!(recorded.len(), 2, "expected two CLI attempts: {recorded:?}");
        assert!(recorded.iter().all(|call| call.starts_with("update_cli:")));
        assert_eq!(recorded[0], recorded[1]);
        assert_eq!(result.status, UpdateStatus::Updated);
    }

    /// Auto mode still fails over for genuine source errors: a CLI failure
    /// falls back to git2 within the source, and exhausting both demotes the
    /// source so the next one is tried.
    #[test]
    fn sync_auto_mode_network_error_still_fails_over() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("repo");
        let ranking = dir.path().join("ranking.json");
        let urls = repository_urls(RepositoryKind::Main, UpdateChannel::Stable);
        save_ranking(&ranking, &SourceRanking::from_urls(&urls)).unwrap();
        let mut cli_results = VecDeque::new();
        cli_results.push_back(Err(UpdaterError::Git("cli fetch failed".to_string())));
        let git = MockGit {
            has_cli: true,
            remote_sha: "remote-sha".to_string(),
            cli_results: Mutex::new(cli_results),
            git2_error: Some("git2 fetch failed".to_string()),
            local_error: None,
            calls: Arc::new(Mutex::new(Vec::new())),
            record_real_delivery: false,
        };
        let calls = Arc::clone(&git.calls);
        let manager = RepoManager::new(git);

        let result = manager
            .sync(
                &RepoSyncOptions {
                    kind: RepositoryKind::Main,
                    channel: UpdateChannel::Stable,
                    target_dir: target,
                    ranking_path: Some(ranking),
                    git_backend: GitBackend::Auto,
                    expected_sha: None,
                },
                &Probe { ok: urls.clone() },
                &crate::NoopOutput,
            )
            .unwrap();

        // First source: CLI failed, git2 fallback failed, source demoted.
        // Second source: CLI succeeded (the result queue is now empty).
        let recorded = calls.lock().unwrap().clone();
        assert_eq!(
            recorded.len(),
            3,
            "expected cli+git2+cli attempts: {recorded:?}"
        );
        assert_eq!(
            recorded[1],
            recorded[0].replace("clone_cli:", "clone_git2:"),
            "the git2 fallback must run on the same failed source"
        );
        let second_url = recorded[2]
            .rsplit_once(':')
            .map(|(prefix, _)| prefix)
            .and_then(|prefix| prefix.strip_prefix("clone_cli:"))
            .expect("clone call records the source url")
            .to_string();
        assert_ne!(
            second_url,
            recorded[0].rsplit_once(':').map(|(p, _)| p).unwrap()
        );
        assert_eq!(result.source_url, second_url);
    }

    /// A stale index.lock blocks the hard reset locally; the error stays
    /// Local (no mirror demotion) and names the lock file, so the user can
    /// resolve it instead of the updater cycling sources.
    #[test]
    fn sync_index_lock_error_does_not_demote_sources() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("repo");
        Repository::init(&target).unwrap();
        let ranking = dir.path().join("ranking.json");
        let urls = repository_urls(RepositoryKind::Cpp, UpdateChannel::Stable);
        save_ranking(&ranking, &SourceRanking::from_urls(&urls)).unwrap();
        let lock_error = "fatal: Unable to create 'C:/installed/.git/index.lock': File exists. \
Another git process seems to be running in this repository, \
or the lock file may be stale";
        let git = MockGit::with_local_error(lock_error);
        let manager = RepoManager::new(git);

        let error = manager
            .sync(
                &RepoSyncOptions {
                    kind: RepositoryKind::Cpp,
                    channel: UpdateChannel::Stable,
                    target_dir: target,
                    ranking_path: Some(ranking.clone()),
                    git_backend: GitBackend::Git2,
                    expected_sha: None,
                },
                &Probe { ok: urls.clone() },
                &crate::NoopOutput,
            )
            .unwrap_err();

        assert!(matches!(error, UpdaterError::Local(_)));
        assert!(error.message().contains("index.lock"));
        let persisted: SourceRanking =
            serde_json::from_str(&fs::read_to_string(&ranking).unwrap()).unwrap();
        assert_eq!(persisted.active_sources().len(), urls.len());
    }

    /// Regression for the Windows failure mode: a running process (for
    /// example BAAS_ocr_server.exe) holds an installed executable, and a hard
    /// reset cannot replace it. The failure is local, keeps the installed
    /// revision, and succeeds once the handle is released.
    #[cfg(windows)]
    #[test]
    fn real_update_reports_local_error_while_file_is_locked() {
        let dir = tempfile::tempdir().unwrap();
        let source_dir = dir.path().join("source");
        let mut init = git2::RepositoryInitOptions::new();
        init.initial_head("master");
        let source = Repository::init_opts(&source_dir, &init).unwrap();
        fs::write(source_dir.join("payload.exe"), b"MZ\0\0v1").unwrap();
        let mut index = source.index().unwrap();
        index.add_path(Path::new("payload.exe")).unwrap();
        let tree_id = index.write_tree().unwrap();
        let tree = source.find_tree(tree_id).unwrap();
        let signature = git2::Signature::now("updater test", "updater@example.invalid").unwrap();
        source
            .commit(Some("HEAD"), &signature, &signature, "v1", &tree, &[])
            .unwrap();
        let installed = RealGitExecutor.local_sha_cli(&source_dir).unwrap();
        let url = source_dir.to_string_lossy().replace('\\', "/");
        let target = dir.path().join("checkout");
        RealGitExecutor.clone_cli(&url, "master", &target).unwrap();

        fs::write(source_dir.join("payload.exe"), b"MZ\0\0v2-longer").unwrap();
        let mut index = source.index().unwrap();
        index.add_path(Path::new("payload.exe")).unwrap();
        let tree_id = index.write_tree().unwrap();
        let tree = source.find_tree(tree_id).unwrap();
        let head = source.head().unwrap().peel_to_commit().unwrap();
        let updated = source
            .commit(Some("HEAD"), &signature, &signature, "v2", &tree, &[&head])
            .unwrap();

        // A real process holds the file with FileShare.None: neither deletion
        // nor write-open can succeed — the same OS-level condition a running
        // OCR server image creates. Plain Rust file handles cannot reproduce
        // this (they permit delete sharing on Windows, verified empirically).
        let holder = spawn_file_holder(&target.join("payload.exe"), dir.path());
        assert!(std::fs::remove_file(target.join("payload.exe")).is_err());
        let error = RealGitExecutor
            .update_cli(&url, "master", &target, None)
            .unwrap_err();
        assert!(
            matches!(error, UpdaterError::Local(_)),
            "CLI phase: expected a Local error, got {error:?}"
        );
        assert!(error.message().contains("payload.exe"));
        // The installed revision was not advanced by the failed update.
        assert_eq!(RealGitExecutor.local_sha_cli(&target).unwrap(), installed);
        drop(holder);

        RealGitExecutor
            .update_cli(&url, "master", &target, None)
            .unwrap();
        assert_eq!(
            fs::read(target.join("payload.exe")).unwrap(),
            b"MZ\0\0v2-longer"
        );
        assert_eq!(
            RealGitExecutor.local_sha_cli(&target).unwrap(),
            updated.to_string()
        );

        // The git2 backend classifies the same locked-file failure locally.
        // Serve the source over smart HTTP: libgit2 rejects shallow fetches
        // over its plain local transport. Git CLI ignores --depth for local clones.
        let source2_dir = dir.path().join("source-git2");
        let source2 = Repository::init_opts(&source2_dir, &init).unwrap();
        fs::write(source2_dir.join("payload.exe"), b"MZ\0\0g1").unwrap();
        let mut index = source2.index().unwrap();
        index.add_path(Path::new("payload.exe")).unwrap();
        let tree_id = index.write_tree().unwrap();
        let tree = source2.find_tree(tree_id).unwrap();
        source2
            .commit(Some("HEAD"), &signature, &signature, "g1", &tree, &[])
            .unwrap();
        let daemon = LocalGitServer::start(dir.path());
        let url2 = format!("{}/source-git2", daemon.url.trim_end_matches("/mirror"));
        let target2 = dir.path().join("checkout-git2");
        RealGitExecutor
            .clone_git2(&url2, "master", &target2, &crate::NoopOutput)
            .unwrap();
        fs::write(source2_dir.join("payload.exe"), b"MZ\0\0g2-longer").unwrap();
        let mut index = source2.index().unwrap();
        index.add_path(Path::new("payload.exe")).unwrap();
        let tree_id = index.write_tree().unwrap();
        let tree = source2.find_tree(tree_id).unwrap();
        let head = source2.head().unwrap().peel_to_commit().unwrap();
        source2
            .commit(Some("HEAD"), &signature, &signature, "g2", &tree, &[&head])
            .unwrap();
        let holder2 = spawn_file_holder(&target2.join("payload.exe"), dir.path());
        assert!(std::fs::remove_file(target2.join("payload.exe")).is_err());
        let error = RealGitExecutor
            .update_git2(&url2, "master", &target2, None, &crate::NoopOutput)
            .unwrap_err();
        assert!(
            matches!(error, UpdaterError::Local(_)),
            "git2 phase: expected a Local error, got {error:?}"
        );
        assert!(error.message().contains("payload.exe"));
        drop(holder2);
        RealGitExecutor
            .update_git2(&url2, "master", &target2, None, &crate::NoopOutput)
            .unwrap();
        assert_eq!(
            fs::read(target2.join("payload.exe")).unwrap(),
            b"MZ\0\0g2-longer"
        );
    }

    /// Guards the file-holder process so an assertion failure still releases
    /// the locked file instead of wedging the temporary directory.
    #[cfg(windows)]
    struct FileHolderGuard(std::process::Child);

    #[cfg(windows)]
    impl Drop for FileHolderGuard {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// Spawns a real process that holds `path` open with FileShare.None and
    /// signals readiness by creating `holder-ready.flag` inside `ready_dir`.
    /// This reproduces the OS-level condition of a running image (for example
    /// BAAS_ocr_server.exe): neither deletion nor write-open can succeed
    /// while the holder lives.
    #[cfg(windows)]
    fn spawn_file_holder(path: &Path, ready_dir: &Path) -> FileHolderGuard {
        use std::os::windows::process::CommandExt;
        use std::sync::atomic::{AtomicUsize, Ordering};
        static HOLDER_SEQ: AtomicUsize = AtomicUsize::new(0);
        let path_literal = path.display().to_string().replace('\'', "''");
        // A unique flag per holder: a stale flag from an earlier holder would
        // make the readiness check pass before this holder owns the file.
        let flag = ready_dir.join(format!(
            "holder-ready-{}.flag",
            HOLDER_SEQ.fetch_add(1, Ordering::SeqCst)
        ));
        let flag_literal = flag.display().to_string().replace('\'', "''");
        let script = format!(
            "$fs = [System.IO.File]::Open('{path_literal}', [System.IO.FileMode]::Open, [System.IO.FileAccess]::ReadWrite, [System.IO.FileShare]::None); \
             Set-Content -LiteralPath '{flag_literal}' -Value 'held'; \
             Start-Sleep -Seconds 60"
        );
        let mut command = std::process::Command::new("powershell.exe");
        command.args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &script,
        ]);
        command.creation_flags(0x08000000);
        let child = command.spawn().unwrap();
        // Powershell startup takes a moment; bound the readiness wait.
        let deadline = Instant::now() + Duration::from_secs(30);
        while !flag.exists() {
            assert!(
                Instant::now() < deadline,
                "the file holder did not become ready"
            );
            thread::sleep(Duration::from_millis(100));
        }
        FileHolderGuard(child)
    }

    #[test]
    fn a_new_check_retries_sources_after_an_offline_check_exhausted_its_budget() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ranking.json");
        let url = "https://source.example".to_string();
        let urls = vec![url.clone()];
        let probes = vec![(url.clone(), url.clone())];
        assert!(SourceSelector::load(Some(&path), &urls).unwrap()
            .next_source(&probes, &Probe { ok: vec![] }, &crate::NoopOutput, "test").is_err());
        let selected = SourceSelector::load(Some(&path), &urls).unwrap()
            .next_source(&probes, &Probe { ok: urls }, &crate::NoopOutput, "test").unwrap();
        assert_eq!(selected, url);
    }

    /// Source selection returns on the first successful response without
    /// waiting for slower probe workers to finish.
    #[test]
    fn source_selector_stops_waiting_after_first_success() {
        #[derive(Clone)]
        struct TimedProbe;

        impl SourceProbe for TimedProbe {
            fn measure(&self, url: &str) -> UpdaterResult<Duration> {
                let delay = if url == "fast" { 10 } else { 300 };
                std::thread::sleep(Duration::from_millis(delay));
                Ok(Duration::from_millis(delay))
            }
        }

        let urls = vec!["slow".to_string(), "fast".to_string()];
        let probes = urls
            .iter()
            .map(|url| (url.clone(), url.clone()))
            .collect::<Vec<_>>();
        let mut selector = SourceSelector::load(None, &urls).unwrap();
        let started = Instant::now();

        let selected = selector
            .next_source(&probes, &TimedProbe, &crate::NoopOutput, "test")
            .unwrap();

        assert_eq!(selected, "fast");
        assert!(started.elapsed() < Duration::from_millis(150));
    }

    /// A successful real operation persists its source and the next run uses
    /// it directly without launching another benchmark.
    #[test]
    fn source_selector_persists_successful_source() {
        #[derive(Clone)]
        struct CountingProbe(Arc<AtomicUsize>);

        impl SourceProbe for CountingProbe {
            fn measure(&self, url: &str) -> UpdaterResult<Duration> {
                self.0.fetch_add(1, Ordering::SeqCst);
                if url == "winner" {
                    Ok(Duration::from_millis(1))
                } else {
                    std::thread::sleep(Duration::from_millis(50));
                    Ok(Duration::from_millis(50))
                }
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sources.json");
        let urls = vec!["other".to_string(), "winner".to_string()];
        let probes = urls
            .iter()
            .map(|url| (url.clone(), url.clone()))
            .collect::<Vec<_>>();
        let calls = Arc::new(AtomicUsize::new(0));
        let mut selector = SourceSelector::load(Some(&path), &urls).unwrap();
        let selected = selector
            .next_source(
                &probes,
                &CountingProbe(Arc::clone(&calls)),
                &crate::NoopOutput,
                "test",
            )
            .unwrap();
        selector.mark_succeeded(&selected).unwrap();

        let later_calls = Arc::new(AtomicUsize::new(0));
        let mut reloaded = SourceSelector::load(Some(&path), &urls).unwrap();
        let reused = reloaded
            .next_source(
                &probes,
                &CountingProbe(Arc::clone(&later_calls)),
                &crate::NoopOutput,
                "test",
            )
            .unwrap();

        assert_eq!(reused, "winner");
        assert_eq!(later_calls.load(Ordering::SeqCst), 0);
    }

    /// Handles the all disabled ranking errors after three cycles workflow.
    #[test]
    fn all_disabled_ranking_errors_after_three_cycles() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ranking.json");
        save_ranking(
            &path,
            &SourceRanking {
                sources: vec![RankedSource {
                    url: "https://fast.example".to_string(),
                    order: -1,
                }],
                all_failed_cycles: 2,
                preferred_url: None,
            },
        )
        .unwrap();

        let loaded = load_or_benchmark_ranking(
            Some(&path),
            &["https://fast.example".to_string()],
            &Probe { ok: Vec::new() },
        )
        .unwrap();

        assert!(loaded.all_disabled());
    }

    fn write_test_executable(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, "#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = fs::metadata(path).unwrap().permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(path, permissions).unwrap();
        }
    }

    #[test]
    fn macos_git_discovery_prefers_path_over_fallbacks() {
        let dir = tempfile::tempdir().unwrap();
        let path_bin = dir.path().join("custom-bin");
        let fallback_bin = dir.path().join("homebrew-bin");
        let path_git = path_bin.join("git");
        let fallback_git = fallback_bin.join("git");
        let shim_git = dir.path().join("usr-bin/git");
        write_test_executable(&path_git);
        write_test_executable(&fallback_git);

        let path_env = std::env::join_paths([&path_bin]).unwrap();
        let clt_checks = Arc::new(AtomicUsize::new(0));
        let clt_checks_ref = Arc::clone(&clt_checks);

        let found = discover_macos_git_cli(
            Some(path_env.as_os_str()),
            &[fallback_bin.as_path()],
            &shim_git,
            || {
                clt_checks_ref.fetch_add(1, Ordering::SeqCst);
                false
            },
            |candidate| candidate == path_git,
        );

        assert_eq!(found.as_deref(), Some(path_git.as_path()));
        assert_eq!(clt_checks.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn macos_git_discovery_skips_shim_without_clt_and_uses_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let usr_bin = dir.path().join("usr-bin");
        let homebrew_bin = dir.path().join("homebrew-bin");
        let shim_git = usr_bin.join("git");
        let homebrew_git = homebrew_bin.join("git");
        write_test_executable(&shim_git);
        write_test_executable(&homebrew_git);

        let path_env = std::env::join_paths([&usr_bin]).unwrap();
        let clt_checks = Arc::new(AtomicUsize::new(0));
        let clt_checks_ref = Arc::clone(&clt_checks);
        let verified = Arc::new(Mutex::new(Vec::new()));
        let verified_ref = Arc::clone(&verified);

        let found = discover_macos_git_cli(
            Some(path_env.as_os_str()),
            &[homebrew_bin.as_path()],
            &shim_git,
            || {
                clt_checks_ref.fetch_add(1, Ordering::SeqCst);
                false
            },
            |candidate| {
                verified_ref.lock().unwrap().push(candidate.to_path_buf());
                true
            },
        );

        assert_eq!(found.as_deref(), Some(homebrew_git.as_path()));
        assert_eq!(clt_checks.load(Ordering::SeqCst), 1);
        assert_eq!(*verified.lock().unwrap(), vec![homebrew_git]);
    }

    #[test]
    fn macos_git_discovery_never_invokes_shim_without_clt_when_no_fallback_exists() {
        let dir = tempfile::tempdir().unwrap();
        let usr_bin = dir.path().join("usr-bin");
        let missing_fallback = dir.path().join("missing-bin");
        let shim_git = usr_bin.join("git");
        write_test_executable(&shim_git);

        let path_env = std::env::join_paths([&usr_bin]).unwrap();
        let verified = Arc::new(AtomicUsize::new(0));
        let verified_ref = Arc::clone(&verified);

        let found = discover_macos_git_cli(
            Some(path_env.as_os_str()),
            &[missing_fallback.as_path()],
            &shim_git,
            || false,
            |_| {
                verified_ref.fetch_add(1, Ordering::SeqCst);
                true
            },
        );

        assert_eq!(found, None);
        assert_eq!(verified.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn macos_git_discovery_uses_shim_when_clt_present_and_falls_back_if_verify_fails() {
        let dir = tempfile::tempdir().unwrap();
        let usr_bin = dir.path().join("usr-bin");
        let homebrew_bin = dir.path().join("homebrew-bin");
        let shim_git = usr_bin.join("git");
        let homebrew_git = homebrew_bin.join("git");
        write_test_executable(&shim_git);
        write_test_executable(&homebrew_git);

        let path_env = std::env::join_paths([&usr_bin]).unwrap();

        let accepted = discover_macos_git_cli(
            Some(path_env.as_os_str()),
            &[homebrew_bin.as_path()],
            &shim_git,
            || true,
            |_| true,
        );
        assert_eq!(accepted.as_deref(), Some(shim_git.as_path()));

        let fell_back = discover_macos_git_cli(
            Some(path_env.as_os_str()),
            &[homebrew_bin.as_path()],
            &shim_git,
            || true,
            |candidate| candidate == homebrew_git,
        );
        assert_eq!(fell_back.as_deref(), Some(homebrew_git.as_path()));
    }

    #[cfg(unix)]
    #[test]
    fn macos_git_discovery_guards_shim_symlink_and_skips_non_executable_files() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let dir = tempfile::tempdir().unwrap();
        let usr_bin = dir.path().join("usr-bin");
        let link_bin = dir.path().join("link-bin");
        let non_exec_bin = dir.path().join("non-exec-bin");
        let dir_entry_bin = dir.path().join("dir-entry-bin");
        let fallback_bin = dir.path().join("homebrew-bin");

        let shim_git = usr_bin.join("git");
        write_test_executable(&shim_git);
        fs::create_dir_all(&link_bin).unwrap();
        symlink(&shim_git, link_bin.join("git")).unwrap();

        fs::create_dir_all(&non_exec_bin).unwrap();
        let non_exec_git = non_exec_bin.join("git");
        fs::write(&non_exec_git, "not executable").unwrap();
        fs::set_permissions(&non_exec_git, fs::Permissions::from_mode(0o644)).unwrap();

        fs::create_dir_all(dir_entry_bin.join("git")).unwrap();

        let fallback_git = fallback_bin.join("git");
        write_test_executable(&fallback_git);

        let path_env =
            std::env::join_paths([&link_bin, &non_exec_bin, &dir_entry_bin, &usr_bin]).unwrap();
        let verified = Arc::new(Mutex::new(Vec::new()));
        let verified_ref = Arc::clone(&verified);

        let found = discover_macos_git_cli(
            Some(path_env.as_os_str()),
            &[fallback_bin.as_path()],
            &shim_git,
            || false,
            |candidate| {
                verified_ref.lock().unwrap().push(candidate.to_path_buf());
                true
            },
        );

        assert_eq!(found.as_deref(), Some(fallback_git.as_path()));
        assert_eq!(*verified.lock().unwrap(), vec![fallback_git]);
    }

    #[test]
    fn macos_developer_dir_check_requires_git_binary() {
        let dir = tempfile::tempdir().unwrap();
        let empty_dev = dir.path().join("empty");
        fs::create_dir_all(&empty_dev).unwrap();
        assert!(!has_macos_developer_git(&empty_dev));

        let clt_dev = dir.path().join("clt");
        write_test_executable(&clt_dev.join("usr/bin/git"));
        assert!(has_macos_developer_git(&clt_dev));

        let toolchain_dev = dir.path().join("xcode");
        write_test_executable(
            &toolchain_dev.join("Toolchains/XcodeDefault.xctoolchain/usr/bin/git"),
        );
        assert!(has_macos_developer_git(&toolchain_dev));
    }

    #[test]
    fn git_cli_cache_runs_detection_once_across_concurrent_callers() {
        use std::sync::Barrier;

        let cache = Arc::new(OnceLock::new());
        let calls = Arc::new(AtomicUsize::new(0));
        let barrier = Arc::new(Barrier::new(8));
        let mut handles = Vec::new();
        for _ in 0..8 {
            let cache = Arc::clone(&cache);
            let calls = Arc::clone(&calls);
            let barrier = Arc::clone(&barrier);
            handles.push(thread::spawn(move || {
                barrier.wait();
                cached_git_cli(&cache, || {
                    calls.fetch_add(1, Ordering::SeqCst);
                    Some(PathBuf::from("/opt/homebrew/bin/git"))
                })
                .map(Path::to_path_buf)
            }));
        }
        for handle in handles {
            assert_eq!(
                handle.join().unwrap(),
                Some(PathBuf::from("/opt/homebrew/bin/git"))
            );
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let empty_cache = OnceLock::new();
        let empty_calls = AtomicUsize::new(0);
        for _ in 0..4 {
            assert_eq!(
                cached_git_cli(&empty_cache, || {
                    empty_calls.fetch_add(1, Ordering::SeqCst);
                    None
                }),
                None
            );
        }
        assert_eq!(empty_calls.load(Ordering::SeqCst), 1);
    }
}
