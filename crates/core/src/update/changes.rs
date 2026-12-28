//! What is new, from the descriptions of the releases on GitLab.

use serde_json::Value;

use super::{is_newer, version_key};

/// The notes of one version.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub version: String,
    /// The day it came out.
    pub date: String,
    /// In Markdown.
    pub notes: String,
}

/// Every version after `have` up to `new`, the newest first: who skips some
/// gets their changes too.
pub fn between(releases: &Value, have: &str, new: &str) -> Vec<Change> {
    let mut all: Vec<Change> = releases
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["upcoming_release"] != true)
        .filter_map(|r| {
            let version = r["tag_name"].as_str()?.trim_start_matches(['v', 'V']);
            let wanted = is_newer(have, version) && !is_newer(new, version) && version_key(version).1;
            let notes = wanted.then(|| tidy(r["description"].as_str().unwrap_or_default()))?;
            let date = r["released_at"].as_str().and_then(|d| d.get(..10)).unwrap_or_default().to_owned();
            Some(Change { version: version.to_owned(), date, notes })
        })
        .collect();
    all.sort_by_key(|c| std::cmp::Reverse(version_key(&c.version)));
    all
}

/// Leaves out what the window says itself: the title with the version, the
/// day and the checksums. Takes away what the editor of GitLab left in some
/// notes: lines that end in `\`, and marks that were escaped.
fn tidy(notes: &str) -> String {
    let mut out = String::new();
    let (mut checksums, mut fenced) = (false, false);
    for line in notes.lines() {
        let start = line.trim_start();
        if start.starts_with("```") {
            fenced = !fenced;
        } else if !fenced {
            let title = start.trim_start_matches('#');
            if title.len() < start.len() && title.starts_with(' ') {
                checksums = title.trim().to_lowercase().starts_with("sha");
                if start.starts_with("# ") {
                    continue;
                }
            }
        }
        if checksums || start.starts_with("Release date:") {
            continue;
        }
        if fenced {
            out.push_str(line);
        } else {
            let line = line.trim_end().trim_end_matches('\\');
            out.push_str(&line.replace("\\*\\*", "").replace("\\`", "`"));
        }
        out.push('\n');
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn skipped_versions_are_not_lost() {
        let r = |tag: &str| json!({"tag_name": tag, "released_at": "2026-12-17T19:54:03.715Z", "description": "- x"});
        let list = json!([r("5.10.0"), r("5.0.0"), r("v5.2.0"), r("5.1.0"), r("5.3.0-beta"), r("6.0")]);
        let found = between(&list, "5.0", "5.10.0");
        let versions: Vec<&str> = found.iter().map(|c| &*c.version).collect();
        assert_eq!(versions, ["5.10.0", "5.2.0", "5.1.0"]);
        assert_eq!((&*found[0].date, &*found[0].notes), ("2026-12-17", "- x"));
    }

    #[test]
    fn notes_as_they_are_on_gitlab() {
        let notes = "# FlairX Mod Manager 4.3\n\nRelease date: 2026-12-17\n\nPatch release.\n\n## Fixes\n\n\
            - The **Outdated** view\\\n  reads \\`mod.json\\`.\n- Moved to **\\*\\*2.7\\*\\***\n\n## SHA-256\n\nThe checksum\n";
        let expected = "Patch release.\n\n## Fixes\n\n\
            - The **Outdated** view\n  reads `mod.json`.\n- Moved to **2.7**";
        assert_eq!(tidy(notes), expected);
        assert_eq!(tidy("```\n# not a title\\\n```"), "```\n# not a title\\\n```");
    }
}
