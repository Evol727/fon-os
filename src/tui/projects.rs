//! Keep navigation data separate from permissions, commands and project files.
use crate::{Result, settings, tr, workspace};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, PartialEq)]
pub(super) struct Project {
    pub path: PathBuf,
    pub label: String,
    pub favorite: bool,
    pub selected: String,
}

#[derive(Default)]
pub(super) struct Projects {
    file: Option<PathBuf>,
    // Most recently visited first. Favorites do not consume one of the five slots.
    pub items: Vec<Project>,
}

fn recordable(path: &Path) -> bool {
    path.is_absolute()
        && path
            .to_str()
            .is_some_and(|s| !s.chars().any(char::is_control))
}

impl Projects {
    pub fn read(dir: Option<PathBuf>) -> Self {
        let Some(dir) = dir else {
            return Self::default();
        };
        let file = dir.join("projects.tsv");
        let mut projects = Self {
            file: Some(file.clone()),
            items: Vec::new(),
        };
        let legacy = !file.exists();
        let path = if legacy { dir.join("recent.txt") } else { file };
        if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
            return projects;
        }
        for line in fs::read_to_string(path).unwrap_or_default().lines() {
            let (favorite, selected, path) = if legacy {
                (false, "", line)
            } else {
                let Some((flag, rest)) = line.split_once('\t') else {
                    continue;
                };
                let Some((selected, path)) = rest.split_once('\t') else {
                    continue;
                };
                if !matches!(flag, "*" | "-")
                    || (!selected.is_empty() && workspace::validate(selected).is_err())
                {
                    continue;
                }
                (flag == "*", selected, path)
            };
            let path = PathBuf::from(path);
            if recordable(&path) && projects.find(&path).is_none() {
                projects.items.push(Project {
                    label: super::home::project_label(&path),
                    path,
                    favorite,
                    selected: selected.into(),
                });
            }
        }
        projects.trim();
        projects
    }

    pub fn find(&self, path: &Path) -> Option<&Project> {
        self.items.iter().find(|p| p.path == path)
    }

    // Only called after the user supplies the new path and Git accepts it.
    pub fn relocate(&mut self, index: usize, path: &Path) -> Result<()> {
        if !recordable(path) {
            return Err(tr("Cannot remember this path.", "无法记录此路径。").into());
        }
        let mut old = self.items.remove(index);
        if let Some(existing) = self.items.iter_mut().find(|p| p.path == path) {
            existing.favorite |= old.favorite;
        } else {
            old.path = path.to_owned();
            old.label = super::home::project_label(path);
            self.items.insert(index, old);
        }
        self.write()
    }

    fn trim(&mut self) {
        let mut count = 0;
        self.items.retain(|p| {
            if p.favorite {
                return true;
            }
            count += 1;
            count <= 5
        });
    }

    pub fn remember(&mut self, path: &Path, selected: &str) -> Result<()> {
        if self
            .items
            .first()
            .is_some_and(|p| p.path == path && p.selected == selected)
        {
            return Ok(());
        }
        if !recordable(path) {
            return Err(tr("Cannot remember this path.", "无法记录此路径。").into());
        }
        let favorite = self.find(path).is_some_and(|p| p.favorite);
        self.items.retain(|p| p.path != path);
        self.items.insert(
            0,
            Project {
                path: path.to_owned(),
                label: super::home::project_label(path),
                favorite,
                selected: selected.into(),
            },
        );
        self.write()
    }

    pub fn write(&mut self) -> Result<()> {
        self.trim();
        let file = self
            .file
            .as_ref()
            .ok_or(tr("No settings folder.", "找不到设置目录。"))?;
        let mut text = String::new();
        for p in &self.items {
            let flag = if p.favorite { '*' } else { '-' };
            text.push_str(&format!("{flag}\t{}\t{}\n", p.selected, p.path.display()));
        }
        settings::write_file(file, &text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upgrades_paths_and_keeps_favorites_and_selection_across_restarts() {
        let dir = crate::demo::create_temp_project("history").unwrap();
        let first = dir.join("项目 1");
        fs::write(
            dir.join("recent.txt"),
            format!("relative\n{}\n{}\n", first.display(), first.display()),
        )
        .unwrap();
        let mut projects = Projects::read(Some(dir.clone()));
        assert_eq!(projects.items.len(), 1);
        projects.items[0].favorite = true;
        projects.remember(&first, "B").unwrap();
        for n in 0..8 {
            projects.remember(&dir.join(n.to_string()), "A").unwrap();
        }
        let mut projects = Projects::read(Some(dir.clone()));
        assert_eq!(projects.items.len(), 6);
        assert!(projects.find(&first).unwrap().favorite);
        assert_eq!(projects.find(&first).unwrap().selected, "B");
        assert_eq!(projects.items[0].path, dir.join("7"));
        projects.remember(&first, "C").unwrap();
        assert_eq!(Projects::read(Some(dir.clone())).items[0].selected, "C");
        projects.items.clear();
        projects.write().unwrap();
        assert!(Projects::read(Some(dir.clone())).items.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }
}
