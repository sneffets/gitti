//! A remote's page on the web, for "Open in Browser" (a remote's menu), "Open Branch in
//! Browser" (a remote branch's) and "Open Remote in Browser…" (the Remote menu / palette).
//!
//! - An `https://` / `http://` remote is its own page: the URL without credentials
//!   (`user:pw@`), a trailing `.git` and `/`; host, port (but the scheme's default) and path
//!   stay.
//! - An ssh remote (`git@host:team/app.git`, `ssh://git@host:2222/team/app.git`) and a
//!   `git://` one only on a server whose web address is known: a well-known host
//!   ([`crate::forge::well_known`]: github.com, gitlab.com, codeberg.org, gitea.com,
//!   `*.ghe.com`; and bitbucket.org) or a self-hosted forge remembered for the signing keys
//!   ([`crate::forge::host_entry`] — its web address may carry a path, `/gitlab`). Then
//!   `<web>/team/app`; the ssh port says nothing about the web server. Any other ssh
//!   server (`gitbox:repos/app.git`) may have no web page at all: no guess.
//! - A local path or `file://` has none.
//!
//! A branch's page needs the server's kind: GitHub `…/tree/<branch>`, GitLab
//! `…/-/tree/<branch>`, Gitea / Forgejo `…/src/branch/<branch>`, Bitbucket
//! `…/src/<branch>`. Where there is no page, the reason is one of the constants below —
//! what a greyed menu entry says. Nothing here runs git or reads the network.

use crate::forge::{self, Forge, ForgeRepo, HostEntry, RemoteUrl, Scheme};
use crate::ops::RemoteInfo;

/// Why a remote has no web page: it has no URL.
pub const NO_URL: &str = "the remote has no URL";
/// … it is a folder on this computer.
pub const LOCAL: &str = "the remote is a local repository";
/// … its ssh / git server's web address is not known.
pub const UNKNOWN_SERVER: &str = "the server's web address is not known";
/// Why a branch has no web page: the server's kind (GitHub, GitLab, …) is not known.
pub const UNKNOWN_KIND: &str = "the server's kind is not known";
/// … its remote is no longer configured (refs of a removed remote).
pub const NO_REMOTE: &str = "its remote is not configured";

/// A server kind whose page layout is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Forge(Forge),
    Bitbucket,
}

/// The web page of remote URL `url`, or why there is none; self-hosted servers from the
/// settings db ([`forge::host_entry`]).
pub fn remote_page(url: &str) -> Result<String, &'static str> {
    remote_page_with(url, &forge::host_entry)
}

/// [`remote_page`] with `known` in place of the settings db (tests).
pub fn remote_page_with(url: &str, known: &dyn Fn(&str) -> Option<HostEntry>) -> Result<String, &'static str> {
    page_and_kind(url, known).map(|(page, _)| page)
}

/// The web page of `branch` (without the remote: `feature/x`) on remote URL `url`.
pub fn branch_page(url: &str, branch: &str) -> Result<String, &'static str> {
    branch_page_with(url, branch, &forge::host_entry)
}

/// [`branch_page`] with `known` in place of the settings db (tests).
pub fn branch_page_with(
    url: &str,
    branch: &str,
    known: &dyn Fn(&str) -> Option<HostEntry>,
) -> Result<String, &'static str> {
    let (page, kind) = page_and_kind(url, known)?;
    let b = encode_path(branch);
    Ok(match kind.ok_or(UNKNOWN_KIND)? {
        Kind::Forge(Forge::GitHub) => format!("{page}/tree/{b}"),
        Kind::Forge(Forge::GitLab) => format!("{page}/-/tree/{b}"),
        Kind::Forge(Forge::Gitea | Forge::Forgejo) => format!("{page}/src/branch/{b}"),
        Kind::Bitbucket => format!("{page}/src/{b}"),
    })
}

/// The web page of remote `r`: from its fetch URL, else from the first of its push URLs
/// that has one; the fetch URL's reason when none has.
pub fn of_remote(r: &RemoteInfo) -> Result<String, &'static str> {
    of_remote_with(r, &forge::host_entry)
}

/// [`of_remote`] with `known` in place of the settings db (tests).
pub fn of_remote_with(r: &RemoteInfo, known: &dyn Fn(&str) -> Option<HostEntry>) -> Result<String, &'static str> {
    pick(r, |url| remote_page_with(url, known))
}

/// The web page of branch `branch` of remote `r` (URLs as [`of_remote`]).
pub fn branch_of_remote(r: &RemoteInfo, branch: &str) -> Result<String, &'static str> {
    branch_of_remote_with(r, branch, &forge::host_entry)
}

/// [`branch_of_remote`] with `known` in place of the settings db (tests).
pub fn branch_of_remote_with(
    r: &RemoteInfo,
    branch: &str,
    known: &dyn Fn(&str) -> Option<HostEntry>,
) -> Result<String, &'static str> {
    pick(r, |url| branch_page_with(url, branch, known))
}

/// The web page of remote branch `short` (`origin/feature/x`; the longest remote name
/// that prefixes it, as git reads it) among `remotes`.
pub fn remote_branch_page(remotes: &[RemoteInfo], short: &str) -> Result<String, &'static str> {
    remote_branch_page_with(remotes, short, &forge::host_entry)
}

/// [`remote_branch_page`] with `known` in place of the settings db (tests).
pub fn remote_branch_page_with(
    remotes: &[RemoteInfo],
    short: &str,
    known: &dyn Fn(&str) -> Option<HostEntry>,
) -> Result<String, &'static str> {
    let names: Vec<String> = remotes.iter().map(|r| r.name.clone()).collect();
    let (remote, branch) = crate::custom_command::split_remote_branch(short, &names);
    let r = remote
        .and_then(|name| remotes.iter().find(|r| r.name == name))
        .ok_or(NO_REMOTE)?;
    branch_of_remote_with(r, &branch, known)
}

fn pick(r: &RemoteInfo, page: impl Fn(&str) -> Result<String, &'static str>) -> Result<String, &'static str> {
    let first = page(&r.fetch_url);
    if first.is_ok() {
        return first;
    }
    r.push_urls
        .iter()
        .chain(std::iter::once(&r.push_url))
        .filter(|u| !u.is_empty() && **u != r.fetch_url)
        .find_map(|u| page(u).ok())
        .ok_or_else(|| first.unwrap_err())
}

/// The page of `url` and its server's kind when known.
fn page_and_kind(
    url: &str,
    known: &dyn Fn(&str) -> Option<HostEntry>,
) -> Result<(String, Option<Kind>), &'static str> {
    let url = url.trim();
    if url.is_empty() {
        return Err(NO_URL);
    }
    let Some(u) = forge::parse_remote_url(url) else {
        // `file://`, a path (`/srv/app.git`, `../app`, `C:\repos\app`) — or a scheme git
        // knows through a helper (`persistent-https://`), whose server is not known.
        return match url.split_once("://") {
            Some((scheme, _)) if !scheme.eq_ignore_ascii_case("file") => Err(UNKNOWN_SERVER),
            _ => Err(LOCAL),
        };
    };
    let well = forge::well_known(&u.host);
    let bitbucket = matches!(u.host.as_str(), "bitbucket.org" | "www.bitbucket.org");
    match u.scheme {
        Scheme::Https | Scheme::Http => {
            let kind = match (&well, bitbucket) {
                (Some((f, _)), _) => Some(Kind::Forge(*f)),
                (None, true) => Some(Kind::Bitbucket),
                _ => known(&u.host_key()).and_then(|e| e.forge).map(Kind::Forge),
            };
            Ok((http_page(&u), kind))
        }
        Scheme::Ssh | Scheme::Git => {
            if u.path.is_empty() {
                return Err(UNKNOWN_SERVER);
            }
            let path = encode_path(&u.path);
            if let Some((f, web)) = well {
                return Ok((format!("{web}/{path}"), Some(Kind::Forge(f))));
            }
            if bitbucket {
                return Ok((format!("https://bitbucket.org/{path}"), Some(Kind::Bitbucket)));
            }
            let entry = known(&u.host_key()).ok_or(UNKNOWN_SERVER)?;
            let forge = entry.forge.ok_or(UNKNOWN_SERVER)?;
            // The web address may hold a path (`https://host/gitlab`) the ssh path repeats.
            let base = ForgeRepo {
                forge: None,
                host: u.host_key(),
                web: u.web_guess(),
                ssh: true,
                remote: String::new(),
                path: u.path.clone(),
            };
            let repo = base.on(Some(forge), &entry.web);
            Ok((format!("{}/{}", repo.web, encode_path(&repo.path)), Some(Kind::Forge(forge))))
        }
    }
}

/// `scheme://host[:port]/path` of an http(s) remote: no user, no default port.
fn http_page(u: &RemoteUrl) -> String {
    let scheme = if u.scheme == Scheme::Http { "http" } else { "https" };
    let host = if u.host.contains(':') { format!("[{}]", u.host) } else { u.host.clone() };
    let port = match (u.scheme, u.port) {
        (Scheme::Https, Some(443)) | (Scheme::Http, Some(80)) | (_, None) => String::new(),
        (_, Some(p)) => format!(":{p}"),
    };
    let path = encode_spaces(&u.path);
    if path.is_empty() {
        format!("{scheme}://{host}{port}")
    } else {
        format!("{scheme}://{host}{port}/{path}")
    }
}

/// A path (ssh remote, branch name) for a URL: what isn't safe in one percent-encoded,
/// `/` kept.
fn encode_path(path: &str) -> String {
    path.split('/').map(forge::pct).collect::<Vec<_>>().join("/")
}

/// An http(s) URL's path as given (it is a URL already), only what a browser link can't
/// hold encoded — a space, a quote.
fn encode_spaces(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        if c.is_whitespace() || c.is_control() || "<>\"'`".contains(c) {
            let mut buf = [0u8; 4];
            for b in c.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: &str) -> Option<HostEntry> {
        None
    }

    fn page(url: &str) -> Result<String, &'static str> {
        remote_page_with(url, &none)
    }

    #[gitti_test::test]
    fn https_remotes_are_their_own_page() {
        let ok = |url: &str, want: &str| assert_eq!(page(url).as_deref(), Ok(want), "{url}");
        ok("https://github.com/team/app.git", "https://github.com/team/app");
        ok("https://github.com/team/app", "https://github.com/team/app");
        ok("https://github.com/team/app.git/", "https://github.com/team/app");
        ok("https://jane:s3cret@gitlab.example.com/team/sub/app.git", "https://gitlab.example.com/team/sub/app");
        ok("https://jane@git.example.com:8443/gitlab/team/app.git", "https://git.example.com:8443/gitlab/team/app");
        ok("https://git.example.com:443/team/app.git", "https://git.example.com/team/app");
        ok("http://git.example.com/team/app.git", "http://git.example.com/team/app");
        ok("http://git.example.com:80/team/app", "http://git.example.com/team/app");
        ok("http://git.example.com:3000/team/app", "http://git.example.com:3000/team/app");
        ok("HTTPS://GitHub.com/Team/App.git", "https://github.com/Team/App");
        ok("https://[::1]:8080/team/app.git", "https://[::1]:8080/team/app");
        ok("https://dev.example.com/org/proj/_git/app", "https://dev.example.com/org/proj/_git/app");
        ok("https://git.example.com/team/my%20app.git", "https://git.example.com/team/my%20app");
        // Never credentials in the page.
        for url in ["https://jane:tok@github.com/team/app.git", "http://me:pw@git.example.com/a/b"] {
            let p = page(url).unwrap();
            assert!(!p.contains('@') && !p.contains("tok") && !p.contains("pw"), "{p}");
        }
    }

    #[gitti_test::test]
    fn ssh_remotes_only_on_known_servers() {
        let ok = |url: &str, want: &str| assert_eq!(page(url).as_deref(), Ok(want), "{url}");
        ok("git@github.com:team/app.git", "https://github.com/team/app");
        ok("github.com:team/app", "https://github.com/team/app");
        ok("ssh://git@github.com/team/app.git", "https://github.com/team/app");
        ok("ssh://git@ssh.github.com:443/team/app.git", "https://github.com/team/app");
        ok("git@gitlab.com:group/sub/app.git", "https://gitlab.com/group/sub/app");
        ok("ssh://git@altssh.gitlab.com:443/group/app.git", "https://gitlab.com/group/app");
        ok("git@codeberg.org:team/app.git", "https://codeberg.org/team/app");
        ok("git@gitea.com:team/app.git", "https://gitea.com/team/app");
        ok("git@bitbucket.org:team/app.git", "https://bitbucket.org/team/app");
        ok("org-1@octo.ghe.com:team/app.git", "https://octo.ghe.com/team/app");
        ok("git://github.com/team/app.git", "https://github.com/team/app");
        ok("ssh://git@github.com:2222/team/app.git", "https://github.com/team/app");
        let err = |url: &str, why: &str| assert_eq!(page(url), Err(why), "{url}");
        err("gitbox:repos/app.git", UNKNOWN_SERVER);
        err("git@gitlab.example.com:team/app.git", UNKNOWN_SERVER);
        err("ssh://git@git.example.com:2222/team/app.git", UNKNOWN_SERVER);
        err("git://git.example.com/app.git", UNKNOWN_SERVER);
        err("git@github.com:", UNKNOWN_SERVER);
        err("persistent-https://git.example.com/app", UNKNOWN_SERVER);
        err("/srv/git/app.git", LOCAL);
        err("../app", LOCAL);
        err("file:///srv/git/app.git", LOCAL);
        err("C:\\repos\\app", LOCAL);
        err("C:/repos/app", LOCAL);
        err("", NO_URL);
    }

    /// A self-hosted forge remembered for the signing keys: its ssh remotes get its web
    /// address (the path the web address holds not twice); a plain git server stays
    /// without page.
    #[gitti_test::test]
    fn ssh_on_remembered_self_hosted_servers() {
        let known = |host: &str| match host {
            "gitlab.example.com" => Some(HostEntry { forge: Some(Forge::GitLab), web: "https://gitlab.example.com".into(), chosen: true }),
            "git.example.com" => Some(HostEntry { forge: Some(Forge::GitLab), web: "https://git.example.com/gitlab".into(), chosen: false }),
            "plain.example.com" => Some(HostEntry { forge: None, web: "https://plain.example.com".into(), chosen: true }),
            _ => None,
        };
        let p = |url: &str| remote_page_with(url, &known);
        assert_eq!(p("git@gitlab.example.com:team/app.git").as_deref(), Ok("https://gitlab.example.com/team/app"));
        assert_eq!(p("ssh://git@gitlab.example.com:2222/team/app.git").as_deref(), Ok("https://gitlab.example.com/team/app"));
        assert_eq!(p("git@git.example.com:team/app.git").as_deref(), Ok("https://git.example.com/gitlab/team/app"));
        assert_eq!(p("git@git.example.com:gitlab/team/app.git").as_deref(), Ok("https://git.example.com/gitlab/team/app"));
        assert_eq!(p("git@plain.example.com:team/app.git"), Err(UNKNOWN_SERVER));
        assert_eq!(
            branch_page_with("git@gitlab.example.com:team/app.git", "main", &known).as_deref(),
            Ok("https://gitlab.example.com/team/app/-/tree/main")
        );
        assert_eq!(
            branch_page_with("https://gitlab.example.com/team/app.git", "main", &known).as_deref(),
            Ok("https://gitlab.example.com/team/app/-/tree/main")
        );
    }

    #[gitti_test::test]
    fn branch_pages_per_forge() {
        let b = |url: &str, branch: &str| branch_page_with(url, branch, &none);
        assert_eq!(b("git@github.com:team/app.git", "main").as_deref(), Ok("https://github.com/team/app/tree/main"));
        assert_eq!(
            b("https://github.com/team/app.git", "feature/x").as_deref(),
            Ok("https://github.com/team/app/tree/feature/x")
        );
        assert_eq!(
            b("https://gitlab.com/group/sub/app.git", "main").as_deref(),
            Ok("https://gitlab.com/group/sub/app/-/tree/main")
        );
        assert_eq!(
            b("git@codeberg.org:team/app.git", "dev").as_deref(),
            Ok("https://codeberg.org/team/app/src/branch/dev")
        );
        assert_eq!(b("https://gitea.com/team/app", "dev").as_deref(), Ok("https://gitea.com/team/app/src/branch/dev"));
        assert_eq!(
            b("https://jane@bitbucket.org/team/app.git", "main").as_deref(),
            Ok("https://bitbucket.org/team/app/src/main")
        );
        // Characters a URL can't hold are encoded, `/` stays.
        assert_eq!(
            b("https://github.com/team/app", "fix/a b#1").as_deref(),
            Ok("https://github.com/team/app/tree/fix/a%20b%231")
        );
        assert_eq!(b("https://git.example.com/team/app.git", "main"), Err(UNKNOWN_KIND));
        assert_eq!(b("gitbox:repos/app.git", "main"), Err(UNKNOWN_SERVER));
        assert_eq!(b("/srv/app.git", "main"), Err(LOCAL));
    }

    /// The fetch URL first; a push URL when the fetch URL has no page (a local mirror to
    /// fetch from, GitHub to push to); the fetch URL's reason when none has.
    #[gitti_test::test]
    fn remotes_try_their_push_urls_too() {
        let remote = |fetch: &str, push: &[&str]| RemoteInfo {
            name: "origin".into(),
            fetch_url: fetch.into(),
            push_url: push.first().unwrap_or(&fetch).to_string(),
            push_urls: if push.is_empty() { vec![fetch.into()] } else { push.iter().map(|s| s.to_string()).collect() },
        };
        let r = remote("https://github.com/team/app.git", &["git@gitlab.com:team/app.git"]);
        assert_eq!(of_remote_with(&r, &none).as_deref(), Ok("https://github.com/team/app"));
        let r = remote("/srv/mirror/app.git", &["gitbox:repos/app.git", "git@github.com:team/app.git"]);
        assert_eq!(of_remote_with(&r, &none).as_deref(), Ok("https://github.com/team/app"));
        assert_eq!(
            branch_of_remote_with(&r, "main", &none).as_deref(),
            Ok("https://github.com/team/app/tree/main")
        );
        let r = remote("/srv/mirror/app.git", &["gitbox:repos/app.git"]);
        assert_eq!(of_remote_with(&r, &none), Err(LOCAL));
        let r = remote("", &[]);
        assert_eq!(of_remote_with(&r, &none), Err(NO_URL));
        // A remote branch: the longest remote name that prefixes it.
        let mut team = remote("git@gitlab.com:team/app.git", &[]);
        team.name = "team".into();
        let mut team_fork = remote("https://github.com/me/app.git", &[]);
        team_fork.name = "team/fork".into();
        let remotes = [team, team_fork];
        assert_eq!(
            remote_branch_page_with(&remotes, "team/fork/feature/x", &none).as_deref(),
            Ok("https://github.com/me/app/tree/feature/x")
        );
        assert_eq!(
            remote_branch_page_with(&remotes, "team/main", &none).as_deref(),
            Ok("https://gitlab.com/team/app/-/tree/main")
        );
        assert_eq!(remote_branch_page_with(&remotes, "gone/main", &none), Err(NO_REMOTE));
    }

    /// Every page is a link the desktop opener takes.
    #[gitti_test::test]
    fn pages_are_web_links() {
        for url in [
            "https://github.com/team/app.git",
            "git@github.com:team/my app.git",
            "https://git.example.com/team/my app.git",
            "https://[::1]:8080/team/app.git",
        ] {
            let p = page(url).unwrap();
            assert!(crate::links::is_web_link(&p), "{url} → {p}");
        }
    }
}
