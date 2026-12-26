//! Local, read-only project discovery. Never run a project tool to identify it.
use super::Projects;
use crate::{directory, protection};
use std::{
    collections::HashSet,
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
};

type Terms = HashSet<String>;

fn fold(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '！'..='～' => char::from_u32(c as u32 - 0xfee0).unwrap(),
            _ => c,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

fn compact(text: &str) -> String {
    fold(text).chars().filter(|c| c.is_alphanumeric()).collect()
}

// Latin words and overlapping pairs for continuous Chinese text. Keep word
// boundaries so e.g. "app" in "happy" is not a reference to the app project.
fn terms(text: &str) -> Terms {
    let mut terms = Terms::new();
    let text = fold(text);
    for s in text.split(|c: char| !c.is_ascii_alphanumeric()) {
        if s.len() >= 3
            && !matches!(
                s,
                "the" | "for" | "and" | "add" | "fix" | "project" | "please" | "readme"
            )
        {
            terms.insert(s.into());
        }
    }
    let mut prev = None;
    for c in text.chars() {
        if !c.is_ascii() && c.is_alphanumeric() {
            if let Some(p) = prev {
                let pair = format!("{p}{c}");
                if !matches!(
                    pair.as_str(),
                    "帮我"
                        | "我在"
                        | "一个"
                        | "项目"
                        | "添加"
                        | "加个"
                        | "修复"
                        | "修改"
                        | "增加"
                        | "一下"
                        | "这个"
                ) {
                    terms.insert(pair);
                }
            }
            prev = Some(c);
        } else {
            prev = None;
        }
    }
    terms
}

fn eligible(dir: &Path) -> bool {
    #[cfg(windows)]
    if !matches!(dir.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_)))
    {
        return false;
    }
    dir.is_absolute()
        && dir.parent().is_some()
        && !dir.components().any(|c| matches!(c, Component::ParentDir))
        && dir.ancestors().all(|p| {
            p.file_name().is_none_or(|n| {
                n.to_str().is_some_and(|s| {
                    !s.starts_with('.')
                        && !s.chars().any(char::is_control)
                        && !protection::sensitive(s)
                        && !matches!(
                            s.to_ascii_lowercase().as_str(),
                            "node_modules" | "target" | "__pycache__"
                        )
                })
            })
        })
        && dir
            .ancestors()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .all(|p| directory(p).is_ok())
}

fn read_intro(path: &Path, words: &mut Terms) -> std::io::Result<Option<String>> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() {
        return Ok(None);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Ok(None);
        }
    }
    let mut bytes = vec![];
    fs::File::open(path)?.take(2048).read_to_end(&mut bytes)?;
    let intro = String::from_utf8_lossy(&bytes);
    words.extend(terms(&intro));
    // A checkout can keep its original directory name after a project rename.
    // Only a short, plain identifier can act as a title, never free-form markup.
    Ok(intro
        .trim_start_matches('\u{feff}')
        .lines()
        .find_map(|line| line.strip_prefix("# "))
        .map(str::trim)
        .filter(|s| {
            (3..=40).contains(&s.len())
                && s.bytes().all(|b| b.is_ascii_alphanumeric())
                && !terms(s).is_empty()
        })
        .map(str::to_owned))
}

// Existing checkouts may still be named Fon OS. Keep the path intact for
// saves and chat history, and only relabel a checkout that identifies itself.
pub(in crate::tui) fn project_label(path: &Path) -> String {
    let folder = path.file_name().unwrap_or_default().to_string_lossy();
    if matches!(folder.to_ascii_lowercase().as_str(), "fon os" | "fon-os")
        && eligible(path)
        && read_intro(&path.join("README.md"), &mut Terms::new())
            .ok()
            .flatten()
            .as_deref()
            == Some(env!("CARGO_PKG_NAME"))
    {
        return env!("CARGO_PKG_NAME").into();
    }
    super::safe(&folder)
}

struct Project {
    path: PathBuf,
    name: String,
    title: Option<String>,
    aliases: Terms,
    keywords: Terms,
}

impl Project {
    fn inspect(path: &Path, known: bool) -> Option<Self> {
        let mut recognized = known;
        let mut names = String::new();
        let mut intros = Vec::new();
        for item in fs::read_dir(path).ok()?.take(128).flatten() {
            let name = item.file_name().to_string_lossy().to_lowercase();
            if matches!(
                name.as_str(),
                ".git"
                    | ".fon"
                    | "cargo.toml"
                    | "package.json"
                    | "pyproject.toml"
                    | "requirements.txt"
                    | "main.py"
                    | "app.py"
                    | "go.mod"
                    | "pom.xml"
                    | "index.html"
                    | "index.js"
                    | "readme.md"
                    | "readme.zh-cn.md"
                    | "composer.json"
                    | "pubspec.yaml"
            ) || name.ends_with(".sln")
                || name.ends_with(".csproj")
            {
                recognized = true;
            }
            if name.starts_with('.') || protection::sensitive(&name) {
                continue;
            }
            if matches!(name.as_str(), "readme.md" | "readme.zh-cn.md") {
                intros.push(item.path());
            }
            names.push(' ');
            names.push_str(name.rsplit_once('.').map_or(&name, |(stem, _)| stem));
        }
        if !recognized {
            return None;
        }
        let mut keywords = terms(&names);
        let mut title = None;
        intros.sort();
        for file in intros.into_iter().take(2) {
            if let Ok(Some(s)) = read_intro(&file, &mut keywords) {
                title.get_or_insert(s);
            }
        }
        let name = path.file_name()?.to_str()?;
        Some(Self {
            path: path.to_owned(),
            name: compact(name),
            title,
            aliases: terms(name),
            keywords,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::tui) enum Reason {
    Other,
    Keywords(usize),
    Part,
    Title,
    Name,
    Exact,
}

pub(in crate::tui) struct Hit {
    pub path: PathBuf,
    pub reason: Reason,
    pub title: Option<String>,
}

pub(in crate::tui) struct Catalog(Vec<Project>);

impl Catalog {
    pub fn discover(cwd: &Path, history: &Projects, home: Option<&Path>) -> Self {
        let mut projects = Vec::new();
        let mut parents = Vec::new();
        let mut seen = HashSet::new();
        let mut visit = |path: &Path, known: bool| {
            if projects.len() == 96
                || !seen.insert(key(path))
                || !eligible(path)
                || home.is_some_and(|h| h.starts_with(path))
            {
                return;
            }
            if let Some(project) = Project::inspect(path, known) {
                projects.push(project);
            }
        };

        // Recent and pinned plain folders also count, even without a manifest.
        for item in &history.items {
            visit(&item.path, true);
            if let Some(parent) = item.path.parent() {
                parents.push(parent.to_owned());
            }
        }
        if eligible(cwd) {
            if let Some(root) = super::containing_project(cwd) {
                visit(&root, true);
            } else {
                visit(cwd, false);
                parents.push(cwd.to_owned());
            }
        }
        if let Some(root) = home {
            parents.extend(
                [
                    "Projects",
                    "Code",
                    "Desktop",
                    "Documents",
                    "source/repos",
                    "项目",
                ]
                .map(|p| root.join(p)),
            );
        }
        let mut scanned = HashSet::new();
        let mut budget = 256;
        for parent in parents {
            if budget == 0 || scanned.len() >= 20 {
                break;
            }
            if !scanned.insert(key(&parent))
                || !eligible(&parent)
                || home.is_some_and(|h| h.starts_with(&parent))
                || super::containing_project(&parent).is_some()
            {
                continue;
            }
            let Ok(entries) = fs::read_dir(parent) else {
                continue;
            };
            for entry in entries.take(256).flatten() {
                if entry.file_type().is_ok_and(|t| t.is_dir()) {
                    visit(&entry.path(), false);
                    budget -= 1;
                    if budget == 0 {
                        break;
                    }
                }
            }
        }
        Self(projects)
    }

    pub fn rank(&self, text: &str) -> Vec<Hit> {
        let query = compact(text);
        let words = terms(text);
        let mut hits = Vec::new();
        for project in &self.0 {
            let name = &project.name;
            let reason = if !query.is_empty() && query == *name {
                Reason::Exact
            } else if name.chars().count() >= 2
                && query.contains(name)
                && (!name.is_ascii()
                    || words.contains(name)
                    || !project.aliases.is_empty() && project.aliases.is_subset(&words))
            {
                Reason::Name
            } else if project
                .title
                .as_ref()
                .is_some_and(|t| words.contains(&t.to_ascii_lowercase()))
            {
                Reason::Title
            } else if (query.chars().count() > 1 && name.contains(&query))
                || !words.is_disjoint(&project.aliases)
            {
                Reason::Part
            } else {
                match words.intersection(&project.keywords).count() {
                    0 => Reason::Other,
                    n => Reason::Keywords(n),
                }
            };
            hits.push(Hit {
                path: project.path.clone(),
                reason,
                title: project.title.clone(),
            });
        }
        // Preserve the user's history order within a group, never break a tie with it.
        hits.sort_by_key(|h| std::cmp::Reverse(h.reason));
        hits
    }
}

fn key(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from(path.to_string_lossy().to_lowercase())
    }
    #[cfg(not(windows))]
    {
        path.to_owned()
    }
}

pub(in crate::tui) fn name_only(text: &str, path: &Path, title: Option<&str>) -> bool {
    let name = compact(&path.file_name().unwrap_or_default().to_string_lossy());
    let query = compact(text);
    let bare = query
        .strip_prefix("打开")
        .or_else(|| query.strip_prefix("open"))
        .unwrap_or(&query);
    !query.is_empty()
        && (name.contains(&query)
            || (!bare.is_empty() && name.starts_with(bare))
            || title
                .is_some_and(|s| s.eq_ignore_ascii_case(bare) || s.eq_ignore_ascii_case(&query)))
}
