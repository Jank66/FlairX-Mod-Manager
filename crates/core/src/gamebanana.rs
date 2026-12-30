//! The public GameBanana API.

use std::collections::HashSet;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::game::Game;
use crate::net;
use crate::queue::parallel;

const API: &str = "https://gamebanana.com/apiv11";
pub const PER_PAGE: usize = 50;
/// Mods of one followed author on a page.
const FOLLOWED: usize = 15;
/// A time range is collected from this many pages at a time.
const RANGE_PAGES: u32 = 10;

/// The API writes `null` where it has nothing, such as the date of an update
/// of a mod that was never updated.
fn or_default<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(d: D) -> std::result::Result<T, D::Error> {
    Option::deserialize(d).map(Option::unwrap_or_default)
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Submitter {
    #[serde(rename = "_idRow", deserialize_with = "or_default")]
    pub id: u64,
    #[serde(rename = "_sName", deserialize_with = "or_default")]
    pub name: String,
    #[serde(rename = "_sProfileUrl", deserialize_with = "or_default")]
    pub url: String,
    #[serde(rename = "_sAvatarUrl")]
    pub avatar: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Image {
    #[serde(rename = "_sType", deserialize_with = "or_default")]
    pub kind: String,
    #[serde(rename = "_sBaseUrl", deserialize_with = "or_default")]
    base: String,
    #[serde(rename = "_sFile", deserialize_with = "or_default")]
    file: String,
    #[serde(rename = "_sFile800")]
    file800: Option<String>,
    #[serde(rename = "_sFile530")]
    file530: Option<String>,
    #[serde(rename = "_sFile220")]
    file220: Option<String>,
    #[serde(rename = "_sFile100")]
    file100: Option<String>,
}

impl Image {
    /// The address of the first of `files` there is, or of the whole picture.
    fn url(&self, files: &[&Option<String>]) -> String {
        let file = files.iter().filter_map(|f| f.as_ref()).find(|f| !f.is_empty()).unwrap_or(&self.file);
        format!("{}/{file}", self.base.trim_end_matches('/'))
    }

    pub fn full(&self) -> String {
        self.url(&[])
    }

    /// For a tile. Only the first picture of a mod has these sizes.
    pub fn tile(&self) -> String {
        self.url(&[&self.file530, &self.file800, &self.file220])
    }

    /// For a tile as wide as a phone.
    pub fn large(&self) -> String {
        self.url(&[&self.file800, &self.file530])
    }

    /// For a strip of small pictures. Every picture has this one.
    pub fn thumb(&self) -> String {
        self.url(&[&self.file100, &self.file220])
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Category {
    #[serde(rename = "_idRow", deserialize_with = "or_default")]
    pub id: u64,
    #[serde(rename = "_sName", deserialize_with = "or_default")]
    pub name: String,
    #[serde(rename = "_sIconUrl")]
    pub icon: Option<String>,
    #[serde(rename = "_aChildren", deserialize_with = "or_default")]
    pub children: Vec<Category>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct File {
    #[serde(rename = "_idRow", deserialize_with = "or_default")]
    pub id: u64,
    #[serde(rename = "_sFile", deserialize_with = "or_default")]
    pub name: String,
    #[serde(rename = "_nFilesize", deserialize_with = "or_default")]
    pub size: u64,
    #[serde(rename = "_sDescription")]
    pub description: Option<String>,
    #[serde(rename = "_sDownloadUrl", deserialize_with = "or_default")]
    pub url: String,
    #[serde(rename = "_tsDateAdded", deserialize_with = "or_default")]
    pub added: i64,
    #[serde(rename = "_nDownloadCount", deserialize_with = "or_default")]
    pub downloads: u64,
    /// An older version that is kept.
    #[serde(rename = "_bIsArchived", deserialize_with = "or_default")]
    pub archived: bool,
}

/// A mod, in a list or with its details.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Entry {
    #[serde(rename = "_idRow", deserialize_with = "or_default")]
    pub id: u64,
    #[serde(rename = "_sName", deserialize_with = "or_default")]
    pub name: String,
    #[serde(rename = "_sProfileUrl", deserialize_with = "or_default")]
    pub url: String,
    #[serde(rename = "_sVersion")]
    pub version: Option<String>,
    #[serde(rename = "_sText")]
    pub text: Option<String>,
    #[serde(rename = "_tsDateAdded", deserialize_with = "or_default")]
    pub added: i64,
    #[serde(rename = "_tsDateUpdated", deserialize_with = "or_default")]
    pub updated: i64,
    #[serde(rename = "_tsDateModified", deserialize_with = "or_default")]
    pub modified: i64,
    #[serde(rename = "_nViewCount", deserialize_with = "or_default")]
    pub views: u64,
    #[serde(rename = "_nLikeCount", deserialize_with = "or_default")]
    pub likes: u64,
    #[serde(rename = "_nDownloadCount", deserialize_with = "or_default")]
    pub downloads: u64,
    #[serde(rename = "_nPostCount", deserialize_with = "or_default")]
    pub posts: u64,
    #[serde(rename = "_aSubmitter")]
    pub submitter: Option<Submitter>,
    #[serde(rename = "_aCategory")]
    pub category: Option<Category>,
    #[serde(rename = "_aGame")]
    pub game: Option<Category>,
    #[serde(rename = "_aFiles")]
    pub files: Option<Vec<File>>,
    #[serde(rename = "_aPreviewMedia")]
    media: Value,
    #[serde(rename = "_bIsTrashed", deserialize_with = "or_default")]
    trashed: bool,
    #[serde(rename = "_bIsWithheld", deserialize_with = "or_default")]
    withheld: bool,
    #[serde(rename = "_bIsPrivate", deserialize_with = "or_default")]
    private: bool,
    #[serde(rename = "_bIsNsfw", deserialize_with = "or_default")]
    nsfw: bool,
    #[serde(rename = "_bHasContentRatings", deserialize_with = "or_default")]
    ratings: bool,
}

impl Entry {
    pub fn is_nsfw(&self) -> bool {
        self.nsfw || self.ratings
    }

    /// Answers of lists often have no address.
    pub fn address(&self) -> String {
        if self.url.is_empty() { format!("https://gamebanana.com/mods/{}", self.id) } else { self.url.clone() }
    }

    pub fn author(&self) -> &str {
        self.submitter.as_ref().map_or("", |s| &s.name)
    }

    /// The v6 API has a plain list where v11 has `{"_aImages": [...]}`.
    pub fn images(&self) -> Vec<Image> {
        let list = self.media.get("_aImages").unwrap_or(&self.media);
        list.as_array().into_iter().flatten().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect()
    }

    /// When the mod last changed for its users.
    pub fn changed(&self) -> i64 {
        if self.updated > 0 { self.updated } else { self.added }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Meta {
    #[serde(rename = "_nRecordCount", deserialize_with = "or_default")]
    count: usize,
    #[serde(rename = "_nPerpage", deserialize_with = "or_default")]
    per_page: usize,
    #[serde(rename = "_bIsComplete", deserialize_with = "or_default")]
    complete: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct Listing<T> {
    #[serde(rename = "_aRecords", default = "Vec::new")]
    records: Vec<T>,
    #[serde(rename = "_aMetadata", default)]
    meta: Meta,
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub entries: Vec<Entry>,
    pub more: bool,
    /// The page to ask for next.
    pub next: u32,
    /// For a time range that is not complete: everything since then is here.
    pub reached: Option<i64>,
    /// Why there is no more, although there should be.
    pub broken: Option<String>,
}

/// Someone who made mods for the game.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Author {
    pub id: u64,
    pub name: String,
    pub avatar: Option<String>,
    #[serde(skip)]
    pub mods: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Order {
    #[default]
    Updated,
    Newest,
    Oldest,
    Likes,
    Views,
    Downloads,
    Comments,
}

impl Order {
    pub const ALL: [Order; 7] =
        [Order::Updated, Order::Newest, Order::Oldest, Order::Likes, Order::Views, Order::Downloads, Order::Comments];

    fn param(self) -> &'static str {
        match self {
            Order::Updated => "_tsDateUpdated,DESC",
            Order::Newest => "_tsDateAdded,DESC",
            Order::Oldest => "_tsDateAdded,ASC",
            Order::Likes => "_nLikeCount,DESC",
            Order::Views => "_nViewCount,DESC",
            Order::Downloads => "_nDownloadCount,DESC",
            Order::Comments => "_nPostCount,DESC",
        }
    }

    /// What the order goes by, largest first.
    fn key(self, e: &Entry) -> i64 {
        match self {
            Order::Updated => e.changed(),
            Order::Newest => e.added,
            Order::Oldest => -e.added,
            Order::Likes => e.likes as i64,
            Order::Views => e.views as i64,
            Order::Downloads => e.downloads as i64,
            Order::Comments => e.posts as i64,
        }
    }

    /// Puts together what several requests brought.
    pub fn sort<T: AsRef<Entry>>(self, list: &mut [T]) {
        list.sort_by_key(|e| std::cmp::Reverse((self.key(e.as_ref()), e.as_ref().id)));
    }
}

impl AsRef<Entry> for Entry {
    fn as_ref(&self) -> &Entry {
        self
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Browse {
    /// A character or [`Game::gamebanana`]'s category of all of them. `None`
    /// is the feed of the whole game, which has an order of its own.
    pub category: Option<u64>,
    pub search: String,
    pub order: Order,
    /// Only mods added or updated in this many days.
    pub days: Option<u32>,
    pub author: Option<u64>,
    /// New mods of all these authors.
    pub followed: Vec<u64>,
    pub page: u32,
}

impl Browse {
    /// The service sorts and dates only what is in a category. What it finds
    /// for a search, and the mods of an author, have an order of their own.
    pub fn can_sort(&self) -> bool {
        self.category.is_some() && self.search.is_empty() && self.author.is_none() && self.followed.is_empty()
    }
}

/// What every kind of request knows. The API refuses a request with a
/// property it does not know in that place, so nothing else belongs here.
const LIST: &str = "_idRow,_sName,_sProfileUrl,_tsDateAdded,_tsDateModified,_tsDateUpdated,_nViewCount,_nLikeCount,\
                    _nDownloadCount,_nPostCount,_aPreviewMedia,_aSubmitter,_bIsNsfw";

/// `found` hears how many mods of a time range are there so far.
pub fn browse(game: Game, b: &Browse, found: &dyn Fn(usize)) -> Result<Page> {
    let page = b.page.max(1);
    if !b.followed.is_empty() {
        return by_followed(game, &b.followed, page);
    }
    match (b.category, b.author) {
        (_, Some(author)) => by_author(game, author, page),
        (Some(category), _) if b.can_sort() => match b.days {
            Some(days) => {
                let since = chrono::Utc::now().timestamp() - i64::from(days) * 86_400;
                recent(since, page, b.order, found, &|order, page| by_category(category, order, page))
            }
            None => by_category(category, b.order, page),
        },
        _ => feed(game, b, page),
    }
}

/// Collects what was added or updated since `since`. These are two lists: a
/// mod without an update has no date in the other one. `page` is the first of
/// the pages that are read in one go.
fn recent(
    since: i64,
    page: u32,
    order: Order,
    found: &dyn Fn(usize),
    fetch: &(dyn Fn(Order, u32) -> Result<Page> + Sync),
) -> Result<Page> {
    type Date = fn(&Entry) -> i64;
    const LISTS: [(Order, Date); 2] = [(Order::Updated, |e| e.updated), (Order::Newest, |e| e.added)];
    let mut open = [true; 2];
    let mut reached = [i64::MAX; 2];
    let mut out = Page { next: page, ..Default::default() };
    let mut seen = HashSet::new();
    while open.contains(&true) && out.next < page + RANGE_PAGES {
        let got: Vec<_> = std::thread::scope(|s| {
            let ask = |i: usize| open[i].then(|| s.spawn(move || fetch(LISTS[i].0, out.next)));
            let jobs = [ask(0), ask(1)];
            jobs.map(|j| j.map(|j| j.join().unwrap_or_else(|_| Err(Error::msg("stopped"))))).into()
        });
        for (i, got) in got.into_iter().enumerate() {
            let p = match got {
                None => continue,
                Some(Ok(p)) => p,
                // What is there already is worth more than an error.
                Some(Err(e)) if !out.entries.is_empty() => {
                    out.broken = Some(e.to_string());
                    break;
                }
                Some(Err(e)) => return Err(e),
            };
            let date = LISTS[i].1;
            reached[i] = p.entries.last().map_or(since, date);
            open[i] = p.more && reached[i] >= since;
            out.entries.extend(p.entries.into_iter().filter(|e| date(e) >= since && seen.insert(e.id)));
        }
        if out.broken.is_some() {
            break;
        }
        out.next += 1;
        found(out.entries.len());
    }
    out.more = open.contains(&true);
    out.reached = out.more.then(|| (0..2).filter(|i| open[*i]).map(|i| reached[i]).max().unwrap_or(since));
    order.sort(&mut out.entries);
    Ok(out)
}

/// The mods of a category. Only v6 sorts by every counter.
fn by_category(category: u64, order: Order, page: u32) -> Result<Page> {
    let url = format!(
        "https://gamebanana.com/apiv6/Mod/ByCategory?_csvProperties={LIST}&_nPerpage={PER_PAGE}&_nPage={page}\
         &_aCategoryRowIds%5B%5D={category}&_sOrderBy={}",
        order.param()
    );
    let (entries, count): (Vec<Entry>, _) = net::json_with_header(&url, "X-GbApi-Metadata_nRecordCount")?;
    let total = count.and_then(|c| c.parse::<usize>().ok());
    let more = total.map_or(entries.len() >= PER_PAGE, |t| page as usize * PER_PAGE < t);
    Ok(Page { entries, more, next: page + 1, ..Default::default() })
}

/// The newest mods of a game, or those that a search finds.
fn feed(game: Game, b: &Browse, page: u32) -> Result<Page> {
    let game_id = game.gamebanana().0;
    let mut url =
        format!("{API}/Game/{game_id}/Subfeed?_nPage={page}&_nPerpage={PER_PAGE}&_csvModelInclusions=Mod");
    if b.search.is_empty() {
        url += "&_sOrderBy=_tsDateUpdated,DESC";
    } else {
        url += &format!("&_sName={}", net::encode(&b.search));
    }
    if let Some(c) = b.category {
        url += &format!("&_aCategoryRowIds%5B%5D={c}");
    }
    let found = listing(net::json(&url)?, page);
    if b.search.is_empty() || found.entries.is_empty() || found.entries.iter().any(|e| matches(e, &b.search)) {
        return Ok(found);
    }
    // The feed did not apply the search: ask the search service of the site.
    let url = format!(
        "{API}/Util/Search/Results?_sModelName=Mod&_sOrder=best_match&_idGameRow={game_id}&_sSearchString={}\
         &_csvFields=name&_nPage={page}",
        net::encode(&b.search)
    );
    Ok(listing(net::json(&url)?, page))
}

/// One of the words is in the name or is the author.
fn matches(e: &Entry, search: &str) -> bool {
    let text = format!("{} {}", e.name, e.author()).to_lowercase();
    search.to_lowercase().split_whitespace().any(|w| text.contains(w))
}

/// Mods of one member for `game`.
fn by_author(game: Game, author: u64, page: u32) -> Result<Page> {
    Ok(listing(net::json(&author_url(game, author, page, PER_PAGE))?, page))
}

/// What several authors made or changed last. One who does not answer costs
/// only his own mods.
fn by_followed(game: Game, authors: &[u64], page: u32) -> Result<Page> {
    // One has no date of an update until there was one, so it takes both.
    let lists: Vec<String> = authors
        .iter()
        .flat_map(|a| ["Generic_LatestUpdated", "Generic_Newest"].map(|sort| (a, sort)))
        .map(|(a, sort)| format!("{}&_sSort={sort}", author_url(game, *a, page, FOLLOWED)))
        .collect();
    let mut out = Page { next: page + 1, ..Default::default() };
    let mut seen = HashSet::new();
    let mut failed = None;
    for got in parallel(&lists, 6, |url| net::json(url).map(|l| listing(l, page))) {
        match got {
            Ok(p) => {
                out.more |= p.more;
                out.entries.extend(p.entries.into_iter().filter(|e| seen.insert(e.id)));
            }
            Err(e) => failed = Some(e),
        }
    }
    if let Some(e) = failed {
        if out.entries.is_empty() {
            return Err(e);
        }
        out.broken = Some(e.to_string());
    }
    out.entries.sort_by_key(|e| std::cmp::Reverse((e.changed(), e.id)));
    Ok(out)
}

fn author_url(game: Game, author: u64, page: u32, per_page: usize) -> String {
    let game = game.gamebanana().0;
    format!(
        "{API}/Mod/Index?_nPerpage={per_page}&_nPage={page}&_aFilters%5BGeneric_Submitter%5D={author}\
         &_aFilters%5BGeneric_Game%5D={game}"
    )
}

/// Members whose name starts with `name` or has it as a word. Most accounts
/// have no mods; only those with some for `game` are kept.
pub fn authors(game: Game, name: &str) -> Vec<Author> {
    #[derive(Deserialize)]
    struct Match {
        id: u64,
        name: String,
        avatar: Option<String>,
    }
    let word = net::encode(name.trim());
    let start = format!("https://api.gamebanana.com/Core/Member/Match?username={word}");
    let search =
        format!("{API}/Util/Search/Results?_sModelName=Member&_sOrder=best_match&_sSearchString={word}&_nPage=1");
    let (start, search) = std::thread::scope(|s| {
        let start = s.spawn(|| or_none(net::json::<Vec<Match>>(&start)));
        (start.join().unwrap_or_default(), or_none(net::json::<Listing<Entry>>(&search)))
    });
    let start = start.into_iter().map(|m| Author { id: m.id, name: m.name, avatar: m.avatar, mods: 0 });
    let search = search.records.into_iter().map(|e| {
        let avatar = e.submitter.and_then(|s| s.avatar);
        Author { id: e.id, name: e.name, avatar, mods: 0 }
    });
    let mut seen = HashSet::new();
    let mut list: Vec<Author> = start.chain(search).filter(|a| seen.insert(a.id)).collect();
    for part in list.chunks_mut(8) {
        std::thread::scope(|s| {
            for a in part {
                let url = author_url(game, a.id, 1, 1);
                s.spawn(move || a.mods = or_none(net::json::<Listing<Value>>(&url)).meta.count);
            }
        });
    }
    list.retain(|a| a.mods > 0);
    list
}

/// Authors are an extra of a search: without them it still works.
fn or_none<T: Default>(answer: Result<T>) -> T {
    answer.inspect_err(|e| log::warn!("authors: {e}")).unwrap_or_default()
}

fn listing(l: Listing<Entry>, page: u32) -> Page {
    // The service decides how many fit a page, whatever was asked for.
    let per_page = if l.meta.per_page > 0 { l.meta.per_page } else { l.records.len() };
    let more = !l.meta.complete && !l.records.is_empty() && page as usize * per_page < l.meta.count;
    Page { entries: l.records, more, next: page + 1, ..Default::default() }
}

pub fn details(id: u64) -> Result<Entry> {
    let url = format!("{API}/Mod/{id}?_csvProperties={LIST},_sText,_aFiles,_aCategory,_aGame,_sVersion");
    let mut e: Entry = net::json(&url)?;
    if e.id == 0 {
        return Err(Error::Gone("gamebanana.com".into()));
    }
    if let Some(files) = &mut e.files {
        // Newest first, and old versions only when there is nothing else.
        files.sort_by_key(|f| (f.archived, std::cmp::Reverse(f.added)));
        if files.iter().any(|f| !f.archived) {
            files.retain(|f| !f.archived);
        }
    }
    Ok(e)
}

/// Categories with a character each: those below the character category.
pub fn characters(game: Game) -> Result<Vec<Category>> {
    Ok(character_leaves(&categories(game)?, u64::from(game.gamebanana().1)))
}

/// All categories of a game, one in the other.
fn categories(game: Game) -> Result<Vec<Category>> {
    let game_id = game.gamebanana().0;
    net::json(&format!("https://gamebanana.com/apiv13/Util/ModCategory/NestedStructure?_idGameRow={game_id}"))
}

/// The characters of a game, and the one that is called `name`, or else
/// another category with that name.
pub fn find_category(game: Game, name: &str) -> Result<(Vec<Category>, Option<Category>)> {
    let tree = categories(game)?;
    let people = character_leaves(&tree, u64::from(game.gamebanana().1));
    let found = by_name(&people, name).or_else(|| by_name(&tree, name)).cloned();
    Ok((people, found))
}

/// Finds a category by its name, whatever the case, spaces and signs are. One
/// that is not inside of others comes first.
fn by_name<'a>(list: &'a [Category], name: &str) -> Option<&'a Category> {
    fn plain(text: &str) -> String {
        text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
    }
    let wanted = plain(name);
    if wanted.is_empty() {
        return None;
    }
    let here = list.iter().find(|c| plain(&c.name) == wanted);
    here.or_else(|| list.iter().find_map(|c| by_name(&c.children, name)))
}

fn character_leaves(tree: &[Category], root: u64) -> Vec<Category> {
    fn find(list: &[Category], id: u64) -> Option<&Category> {
        list.iter().find_map(|c| if c.id == id { Some(c) } else { find(&c.children, id) })
    }
    fn leaves(c: &Category, out: &mut Vec<Category>) {
        if c.children.is_empty() {
            out.push(c.clone());
        }
        c.children.iter().for_each(|c| leaves(c, out));
    }
    let mut out = Vec::new();
    if let Some(c) = find(tree, root) {
        c.children.iter().for_each(|c| leaves(c, &mut out));
    }
    out.sort_by_key(|c| c.name.to_lowercase());
    out.dedup_by_key(|c| c.id);
    out
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Comment {
    #[serde(rename = "_idRow", deserialize_with = "or_default")]
    pub id: u64,
    #[serde(rename = "_aPoster", deserialize_with = "or_default")]
    pub poster: Submitter,
    #[serde(rename = "_sText", deserialize_with = "or_default")]
    pub text: String,
    #[serde(rename = "_tsDateAdded", deserialize_with = "or_default")]
    pub added: i64,
    #[serde(rename = "_nReplyCount", deserialize_with = "or_default")]
    pub reply_count: u32,
    #[serde(skip)]
    pub replies: Replies,
}

/// They are asked for when the user wants to see them.
#[derive(Clone, Debug, Default)]
pub enum Replies {
    #[default]
    Unknown,
    Loading,
    Here(Vec<Comment>),
}

impl Comment {
    /// The one with this id, here or among the replies.
    pub fn find(list: &mut [Comment], id: u64) -> Option<&mut Comment> {
        list.iter_mut().find_map(|c| {
            if c.id == id {
                return Some(c);
            }
            match &mut c.replies {
                Replies::Here(list) => Self::find(list, id),
                _ => None,
            }
        })
    }

    /// Deleted comments stay in the list, without their author.
    fn is_there(&self) -> bool {
        self.poster.id != 0
    }
}

/// One page of comments, without their replies, and whether there are more.
pub fn comments(id: u64, page: u32) -> Result<(Vec<Comment>, bool)> {
    posts("Mod", id, page)
}

/// The replies to a comment.
pub fn replies(comment: u64) -> Result<Vec<Comment>> {
    const MOST: u32 = 5;
    let mut all = Vec::new();
    for page in 1..=MOST {
        let (list, more) = posts("Post", comment, page)?;
        all.extend(list);
        if !more {
            break;
        }
    }
    Ok(all)
}

fn posts(of: &str, id: u64, page: u32) -> Result<(Vec<Comment>, bool)> {
    let mut l: Listing<Comment> = net::json(&format!("{API}/{of}/{id}/Posts?_nPage={page}&_nPerpage=15"))?;
    let more = !l.meta.complete && !l.records.is_empty();
    l.records.retain(Comment::is_there);
    Ok((l.records, more))
}

/// `(kind, id)` of a GameBanana address, such as `("Mod", 531649)`.
pub fn parse_url(url: &str) -> Option<(String, u64)> {
    let rest = url.trim().split("gamebanana.com/").nth(1)?;
    let mut parts = rest.split(['/', '?', '#']);
    let kind = parts.next()?.trim_end_matches('s');
    let id = parts.next()?.parse().ok()?;
    let first = kind.chars().next()?.to_ascii_uppercase();
    Some((format!("{first}{}", kind.get(1..)?), id))
}

/// Author, version and dates, for the check of installed mods. `None` if the
/// page is there for nobody else any more: the service answers for a mod that
/// was removed as for any other, only with nothing in it.
pub fn metadata(url: &str) -> Result<Option<Entry>> {
    let (kind, id) = parse_url(url).ok_or_else(|| Error::msg("not a GameBanana address"))?;
    let what = "_aSubmitter,_sVersion,_tsDateAdded,_tsDateUpdated,_bIsTrashed,_bIsWithheld,_bIsPrivate";
    match net::json::<Entry>(&format!("{API}/{kind}/{id}?_csvProperties={what}")) {
        Ok(e) => Ok(Some(e).filter(|e| !(e.trashed || e.withheld || e.private))),
        Err(Error::Gone(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Addresses of the full size screenshots.
pub fn screenshots(url: &str) -> Result<Vec<String>> {
    let (kind, id) = parse_url(url).ok_or_else(|| Error::msg("not a GameBanana address"))?;
    let e: Entry = net::json(&format!("{API}/{kind}/{id}?_csvProperties=_aPreviewMedia"))?;
    Ok(e.images().iter().map(Image::full).collect())
}

pub fn tool_files(id: u32) -> Result<Vec<File>> {
    let e: Entry = net::json(&format!("{API}/Tool/{id}?_csvProperties=_aFiles"))?;
    Ok(e.files.unwrap_or_default())
}

/// Turns the HTML of descriptions and comments into plain paragraphs.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        push_text(&mut out, &rest[..i]);
        let Some(end) = rest[i..].find('>') else { break };
        let tag = rest[i + 1..i + end].trim().to_lowercase();
        rest = &rest[i + end + 1..];
        let name: String = tag.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '/').collect();
        match name.as_str() {
            "br" | "br/" => out.push('\n'),
            "li" => out.push_str("\n• "),
            "p" | "/p" | "div" | "/div" | "/ul" | "/ol" | "h1" | "h2" | "h3" | "h4" | "/h1" | "/h2" | "/h3" | "/h4"
            | "/blockquote" | "hr" => {
                if !out.ends_with("\n\n") && !out.is_empty() {
                    out.push('\n');
                }
            }
            "style" | "script" => {
                let close = format!("</{name}");
                rest = rest.to_lowercase().find(&close).map_or("", |i| rest.get(i..).unwrap_or(""));
            }
            _ => {}
        }
    }
    push_text(&mut out, rest);
    let mut lines: Vec<&str> = out.lines().map(str::trim).collect();
    lines.dedup_by(|a, b| a.is_empty() && b.is_empty());
    lines.join("\n").trim().to_owned()
}

fn push_text(out: &mut String, text: &str) {
    const NAMED: [(&str, &str); 9] = [
        ("&nbsp;", " "), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#039;", "'"), ("&#39;", "'"),
        ("&apos;", "'"), ("&ndash;", "–"), ("&amp;", "&"),
    ];
    let mut text = text.replace(['\n', '\r', '\t'], " ");
    for (a, b) in NAMED {
        text = text.replace(a, b);
    }
    out.push_str(&text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(parse_url("https://gamebanana.com/mods/531649#x"), Some(("Mod".into(), 531649)));
        assert_eq!(parse_url("https://gamebanana.com/tools/5"), Some(("Tool".into(), 5)));
        assert_eq!(parse_url("https://example.com/mods/5"), None);
    }

    #[test]
    fn both_picture_forms() {
        let v11 = r#"{"_idRow":1,"_aPreviewMedia":{"_aImages":[{"_sType":"screenshot","_sBaseUrl":"https://i/","_sFile":"a.jpg","_sFile220":"220.jpg"}]}}"#;
        let v6 = r#"{"_idRow":1,"_aPreviewMedia":[{"_sType":"screenshot","_sBaseUrl":"https://i","_sFile":"a.jpg"}]}"#;
        let e: Entry = serde_json::from_str(v11).unwrap();
        assert_eq!(e.images()[0].tile(), "https://i/220.jpg");
        let e: Entry = serde_json::from_str(v6).unwrap();
        assert_eq!(e.images()[0].full(), "https://i/a.jpg");
    }

    /// As the service answers for a mod that was never updated, shortened.
    #[test]
    fn nothing_is_null_in_the_answers() {
        let text = r#"{"_idRow":7,"_tsDateUpdated":null,"_tsDateAdded":5,"_nPostCount":null,"_sVersion":null,"_bIsNsfw":null,
            "_aPreviewMedia":null,"_aSubmitter":{"_idRow":1,"_sName":"a","_sProfileUrl":null},"_aFiles":[{"_idRow":2,"_sFile":"x.rar",
            "_nFilesize":1,"_tsDateAdded":null,"_bIsArchived":true}]}"#;
        let e: Entry = serde_json::from_str(text).unwrap();
        assert_eq!((e.id, e.changed(), e.posts, e.author()), (7, 5, 0, "a"));
        assert!(e.images().is_empty() && e.files.unwrap()[0].archived);
    }

    #[test]
    fn deleted_comments_are_left_out() {
        let text = r#"[{"_idRow":1,"_sText":"[trashed]"},{"_idRow":2,"_sText":"<p>ok</p>","_aPoster":{"_idRow":3,"_sName":"b"}}]"#;
        let mut list: Vec<Comment> = serde_json::from_str(text).unwrap();
        list.retain(Comment::is_there);
        assert_eq!(list.iter().map(|c| c.id).collect::<Vec<_>>(), [2]);
    }

    /// Two lists of the service, 50 to a page: one by the day of the update,
    /// and one by the day a mod was added.
    fn lists(order: Order, page: u32) -> Result<Page> {
        // Mod n was added on day 3000 - n. Every second one has an update a
        // day later, the others have none.
        let mut all: Vec<Entry> = (0..2000)
            .map(|n| Entry { id: n, added: 3000 - n as i64, likes: n, ..Default::default() })
            .map(|e| Entry { updated: if e.id % 2 == 0 { e.added + 1 } else { 0 }, ..e })
            .collect();
        let date = |e: &Entry| if order == Order::Updated { e.updated } else { e.added };
        all.sort_by_key(|e| std::cmp::Reverse(date(e)));
        let entries: Vec<_> = all.into_iter().skip((page as usize - 1) * PER_PAGE).take(PER_PAGE).collect();
        Ok(Page { more: page < 40, entries, next: page + 1, ..Default::default() })
    }

    #[test]
    fn a_time_range_has_mods_without_an_update_too() {
        let p = recent(2900, 1, Order::Likes, &|_| {}, &lists).unwrap();
        assert!(!p.more && p.reached.is_none() && p.broken.is_none());
        // Numbers 0 to 100, although every second one has no update.
        assert_eq!(p.entries.len(), 101);
        assert!(p.entries.is_sorted_by_key(|e| std::cmp::Reverse(e.likes)));
    }

    #[test]
    fn a_long_time_range_goes_on_where_it_stopped() {
        let first = recent(1500, 1, Order::Newest, &|_| {}, &lists).unwrap();
        assert!(first.more && first.next == 11);
        let since = first.reached.unwrap();
        assert!(first.entries.iter().filter(|e| e.added > since).count() == (3000 - since) as usize);
        let mut all = first.entries;
        let mut page = 11;
        loop {
            let p = recent(1500, page, Order::Newest, &|_| {}, &lists).unwrap();
            all.extend(p.entries);
            if !p.more {
                break;
            }
            page = p.next;
        }
        let ids: HashSet<u64> = all.iter().map(|e| e.id).collect();
        assert_eq!(ids.len(), 1501);
    }

    #[test]
    fn a_page_that_fails_costs_only_itself() {
        let fetch = |order, page| if page == 3 { Err(Error::msg("gone")) } else { lists(order, page) };
        let p = recent(0, 1, Order::Updated, &|_| {}, &fetch).unwrap();
        assert!(p.entries.len() >= 100 && p.more && p.next == 3);
        assert_eq!(p.broken.as_deref(), Some("gone"));
        assert!(recent(0, 3, Order::Updated, &|_| {}, &fetch).is_err(), "nothing to keep");
    }

    #[test]
    fn only_a_category_can_be_sorted() {
        let skins = Browse { category: Some(1), ..Default::default() };
        assert!(skins.can_sort() && !Browse::default().can_sort());
        assert!(!Browse { search: "x".into(), ..skins }.can_sort());
    }

    /// Asks the real service: `cargo test -p flairx-core live -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs the network"]
    fn live() {
        let game = Game::Genshin;
        let ask = |b: Browse| {
            let p = browse(game, &b, &|n| println!("  {n} so far")).unwrap();
            let first: Vec<_> = p.entries.iter().take(3).map(|e| (&e.name, e.likes)).collect();
            println!("{b:?}\n  {} entries, more: {}, {first:?}", p.entries.len(), p.more);
            p
        };
        assert!(!ask(Browse::default()).entries.is_empty());
        let skins = Some(u64::from(game.gamebanana().1));
        let liked = ask(Browse { category: skins, order: Order::Likes, ..Default::default() });
        assert!(liked.entries.is_sorted_by_key(|e| std::cmp::Reverse(e.likes)));
        let month = ask(Browse { category: skins, order: Order::Likes, days: Some(30), ..Default::default() });
        println!("  complete since {:?}, broken: {:?}", month.reached, month.broken);
        let found = ask(Browse { search: "raiden".into(), ..Default::default() });
        assert!(found.entries.iter().any(|e| matches(e, "raiden")));
        let theirs = ask(Browse { search: "hazeker".into(), ..Default::default() });
        assert!(!theirs.entries.is_empty());
        let author = authors(game, "hazeker").into_iter().find(|a| a.name == "Hazeker").unwrap();
        assert_eq!(ask(Browse { author: Some(author.id), ..Default::default() }).entries.len(), author.mods.min(PER_PAGE));
        let people = characters(game).unwrap();
        assert!(people.len() > 20);
        ask(Browse { category: Some(people[0].id), days: Some(90), order: Order::Downloads, ..Default::default() });
        let one = details(found.entries[0].id).unwrap();
        assert!(one.files.as_ref().is_some_and(|f| !f.is_empty()) && !one.images().is_empty());
        ask(Browse { author: one.submitter.as_ref().map(|s| s.id), ..Default::default() });
        comments(one.id, 1).unwrap();
    }

    #[test]
    fn html() {
        assert_eq!(html_to_text("<p>A &amp; B<br>C</p><ul><li>x</li><li>y</li></ul>"), "A & B\nC\n\n• x\n• y");
    }

    #[test]
    fn leaves() {
        let tree = r#"[{"_idRow":1,"_sName":"Root","_aChildren":[{"_idRow":9,"_sName":"Characters","_aChildren":[
            {"_idRow":3,"_sName":"Zhu","_aChildren":[]},{"_idRow":4,"_sName":"Anby"}]},{"_idRow":5,"_sName":"UI"}]}]"#;
        let tree: Vec<Category> = serde_json::from_str(tree).unwrap();
        let names: Vec<_> = character_leaves(&tree, 9).into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["Anby", "Zhu"]);
        let id = |name: &str| by_name(&tree, name).map(|c| c.id);
        assert_eq!((id("anby"), id("Z-h u"), id("ui"), id("Billy"), id("?")), (Some(4), Some(3), Some(5), None, None));
    }
}
