//! Where the releases are. The settings have the addresses, and the page of
//! FlairX on GameBanana says when they are others, so they can move when an
//! account is gone.

use serde_json::Value;

use super::Source;
use crate::error::{Error, Result};
use crate::net;
use crate::settings::Settings;

pub const PAGE: &str = "https://gamebanana.com/tools/20322";
const HOSTS: [&str; 2] = ["github.com/", "gitlab.com/"];
/// Account and name of the project.
const HOME: [&str; 2] = ["Jank66/FlairX-Mod-Manager", "Jank8/flairx-mod-manager"];

/// The address of a project, as the settings show it.
fn address(at: Source, project: &str) -> String {
    format!("https://{}{project}", HOSTS[at as usize])
}

pub fn default_address(at: Source) -> String {
    address(at, HOME[at as usize])
}

/// The projects the page names, for each source.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said([Option<String>; 2]);

impl Said {
    /// Asks the page of the settings.
    pub fn ask(s: &Settings) -> Result<Self> {
        let page = api(&s.update_page).or_else(|| api(PAGE)).ok_or_else(|| Error::msg("no page"))?;
        let page: Value = net::json(&page)?;
        Ok(Self::read(page["_sText"].as_str().unwrap_or_default()))
    }

    /// `text` has a line `Update-GitHub: ` with the address of the project,
    /// and one for GitLab.
    fn read(text: &str) -> Self {
        Self([behind(text, "update-github:", HOSTS[0]), behind(text, "update-gitlab:", HOSTS[1])])
    }

    /// Takes over what is another address than the page had before. One the
    /// user put in stays until then.
    pub fn apply(&self, s: &mut Settings) {
        s.update_said.resize(2, String::new());
        for at in [Source::GitHub, Source::GitLab] {
            let i = at as usize;
            let Some(new) = &self.0[i] else { continue };
            let old = if s.update_said[i].is_empty() { HOME[i] } else { &s.update_said[i] };
            if old != new {
                log::info!("{} is at {new} now", Source::NAMES[i]);
                *field(s, at) = address(at, new);
            }
            s.update_said[i].clone_from(new);
        }
    }
}

/// The address of `at` in the settings.
pub fn field(s: &mut Settings, at: Source) -> &mut String {
    match at {
        Source::GitHub => &mut s.update_github,
        Source::GitLab => &mut s.update_gitlab,
    }
}

/// The list of releases of `at`. What is no address counts as what the page
/// said last.
pub fn releases(s: &Settings, at: Source) -> String {
    let i = at as usize;
    let own = if at == Source::GitHub { &s.update_github } else { &s.update_gitlab };
    let said = s.update_said.get(i).filter(|p| !p.is_empty());
    let p = project(own, HOSTS[i]).or_else(|| said.cloned()).unwrap_or_else(|| HOME[i].into());
    match at {
        Source::GitHub => format!("https://api.github.com/repos/{p}/releases?per_page=100"),
        Source::GitLab => {
            format!("https://gitlab.com/api/v4/projects/{}/releases?per_page=100", p.replace('/', "%2F"))
        }
    }
}

/// Something updates depend on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Page,
    GitHub,
    GitLab,
}

/// The address that is asked for `place`, and whether it is the one the
/// settings have. What is no link there is not used.
pub fn asked(s: &Settings, place: Place) -> (String, bool) {
    let repo = |at, own: &str| (releases(s, at), own.trim().is_empty() || project(own, HOSTS[at as usize]).is_some());
    match place {
        Place::Page => match api(&s.update_page) {
            Some(page) => (page, true),
            None => (api(PAGE).unwrap_or_default(), s.update_page.trim().is_empty()),
        },
        Place::GitHub => repo(Source::GitHub, &s.update_github),
        Place::GitLab => repo(Source::GitLab, &s.update_gitlab),
    }
}

/// Asks an address of [`asked`]: the newest version for this system in a
/// project, or what the page names. `None` if it answers but has nothing.
pub fn try_out(address: &str, place: Place) -> Result<Option<String>> {
    if place != Place::Page {
        return Ok(super::pick(&super::list(address)?, "0", super::PACKAGE, net::text)?.map(|r| r.version));
    }
    let page: Value = net::json(address)?;
    let said = Said::read(page["_sText"].as_str().unwrap_or_default()).0;
    Ok(said.into_iter().flatten().reduce(|a, b| format!("{a}, {b}")))
}

/// Where the text of a page such as `https://gamebanana.com/tools/20322` is.
fn api(page: &str) -> Option<String> {
    let (kind, id) = page.trim().split_once("gamebanana.com/")?.1.split_once('/')?;
    let kind = match kind {
        "tools" => "Tool",
        "mods" => "Mod",
        _ => return None,
    };
    let id: u64 = id.split(['/', '?', '#']).next()?.parse().ok()?;
    Some(format!("https://gamebanana.com/apiv11/{kind}/{id}?_csvProperties=_sText"))
}

/// The project in the address behind `label`, on the same line.
fn behind(text: &str, label: &str, host: &str) -> Option<String> {
    // The same length, so places in one are places in the other.
    let low = text.to_ascii_lowercase();
    let from = low.find(label)? + label.len();
    let end = ["<br", "</p", "</li", "</div", "\n", "update-"].iter().filter_map(|e| low[from..].find(e)).min();
    let line = &text[from..end.map_or(text.len(), |e| from + e)];
    project(&line[line.find("https://")?..], host)
}

/// `account/name` from an address. Only of `host`: nothing leads to anywhere
/// else.
fn project(address: &str, host: &str) -> Option<String> {
    let address = address.trim();
    let address = address.strip_prefix("https://").or(address.strip_prefix("http://")).unwrap_or(address);
    let address = address.strip_prefix("www.").unwrap_or(address);
    let ours = address.get(..host.len()).is_some_and(|a| a.eq_ignore_ascii_case(host));
    let path = address.get(host.len()..).filter(|_| ours)?;
    let path = path.split(|c: char| !(c.is_ascii_alphanumeric() || "-_./".contains(c))).next()?;
    let mut parts = path.split('/').filter(|p| !p.is_empty());
    let (account, name) = (parts.next()?, parts.next()?);
    let name = name.trim_end_matches('.').trim_end_matches(".git");
    (!account.starts_with('.') && !name.is_empty() && !name.starts_with('.')).then(|| format!("{account}/{name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> [Option<String>; 2] {
        Said::read(text).0
    }

    #[test]
    fn the_page_says_where_the_releases_are() {
        // As it is on GameBanana, with other links before.
        let text = "<a href=\"https://gitlab.com/Else/where/-/releases\">DOWNLOAD</a><br><i>Żółw</i><br><br>\
            Update-GitHub: https://github.com/New-One/FlairX.App<br>Update-GitLab: https://gitlab.com/Jank8/flairx-mod-manager";
        assert_eq!(read(text), [Some("New-One/FlairX.App".into()), Some("Jank8/flairx-mod-manager".into())]);
        // As links, with more behind the name, and only one of them.
        let text = "<p>update-gitlab: <a href=\"https://gitlab.com/X/y/-/releases\" target=\"_blank\">https://gitl...</a></p>";
        assert_eq!(read(text), [None, Some("X/y".into())]);
        assert_eq!(read("Update-GitHub: https://github.com/X/y.git."), [Some("X/y".into()), None]);
    }

    #[test]
    fn it_leads_to_no_other_host() {
        for bad in [
            "",
            "Update-GitHub:",
            "Update-GitHub: https://github.com/only",
            "Update-GitHub: https://github.com.evil.test/X/y",
            "Update-GitHub: https://evil.test/https://github.com/X/y",
            "Update-GitHub: https://github.com/../y",
            "Update-GitHub: soon<br>https://github.com/X/y",
            "https://github.com/X/y",
        ] {
            assert_eq!(read(bad), [None, None], "{bad}");
        }
    }

    #[test]
    fn the_addresses_follow_the_page() {
        let mut s = Settings::default();
        let page = |github: &str| Said::read(&format!("Update-GitHub: https://github.com/{github}"));
        page(HOME[0]).apply(&mut s);
        assert_eq!(s.update_github, default_address(Source::GitHub));
        // What the user puts in stays while the page says what it said.
        s.update_github = "github.com/Own/one".into();
        page(HOME[0]).apply(&mut s);
        assert!(releases(&s, Source::GitHub).contains("/Own/one/"));
        page("New/place").apply(&mut s);
        assert_eq!(s.update_github, "https://github.com/New/place");
        // Nonsense and nothing count as what the page said.
        for own in ["", "https://evil.test/a/b", "github.com"] {
            s.update_github = own.into();
            assert_eq!(releases(&s, Source::GitHub), "https://api.github.com/repos/New/place/releases?per_page=100");
        }
        let gitlab = "https://gitlab.com/api/v4/projects/Jank8%2Fflairx-mod-manager/releases?per_page=100";
        assert_eq!(releases(&s, Source::GitLab), gitlab);
        Said::default().apply(&mut s);
        assert_eq!(releases(&s, Source::GitLab), gitlab);
    }

    #[test]
    fn pages() {
        let tool = "https://gamebanana.com/apiv11/Tool/20322?_csvProperties=_sText";
        for page in [PAGE, "gamebanana.com/tools/20322/", " https://gamebanana.com/tools/20322?x=1 "] {
            assert_eq!(api(page).as_deref(), Some(tool), "{page}");
        }
        let mut s = Settings { update_page: "https://evil.test/tools/1".into(), ..Settings::default() };
        assert_eq!(asked(&s, Place::Page), (tool.into(), false));
        s.update_page.clear();
        assert_eq!(asked(&s, Place::Page), (tool.into(), true));
        s.update_gitlab = "https://github.com/X/y".into();
        assert!(asked(&s, Place::GitHub).1 && !asked(&s, Place::GitLab).1);
        assert!(api("https://gamebanana.com/mods/5").unwrap().contains("/Mod/5?"));
        assert!(["", "https://evil.test/tools/1", "https://gamebanana.com/tools/x"].iter().all(|p| api(p).is_none()));
    }
}
