use crate::Result;
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        LazyLock,
        atomic::{AtomicUsize, Ordering},
    },
};

pub struct Language {
    pub code: &'static str,
    pub name: &'static str,
}

// The picker uses native names so it stays readable in an unfamiliar language.
pub const LANGUAGES: &[Language] = &[
    Language {
        code: "en",
        name: "English",
    },
    Language {
        code: "zh",
        name: "简体中文",
    },
];

fn language_index(code: &str) -> Option<usize> {
    LANGUAGES.iter().position(|language| language.code == code)
}

pub fn state_dir() -> Option<PathBuf> {
    let var = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    var("FON_STATE_DIR").or_else(|| {
        #[cfg(windows)]
        let dir = var("LOCALAPPDATA");
        #[cfg(not(windows))]
        let dir =
            var("XDG_STATE_HOME").or_else(|| var("HOME").map(|home| home.join(".local/state")));
        dir.map(|d| d.join("fon"))
    })
}

fn read_language() -> Option<usize> {
    let path = state_dir()?.join("language.txt");
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 16 {
        return None;
    }
    let code = fs::read_to_string(path).ok()?;
    language_index(code.trim())
}

fn env_language(key: &str) -> Option<usize> {
    env::var(key)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(|s| locale_index(&s))
}

#[cfg(windows)]
fn system_language() -> usize {
    // Explorer starts executables without a POSIX locale, and terminal
    // launchers frequently inject a neutral C.UTF-8 locale on Chinese systems.
    locale_index(if mone_appcontainer::chinese_display_language() {
        "zh"
    } else {
        "en"
    })
}

#[cfg(not(windows))]
fn system_language() -> usize {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(env_language)
        .unwrap_or(0)
}

fn locale_index(locale: &str) -> usize {
    let code = locale
        .trim()
        .split(['-', '_', '.', '@'])
        .next()
        .unwrap_or_default();
    language_index(&code.to_ascii_lowercase()).unwrap_or(0)
}

// Explicit overrides are temporary. A launcher default must never hide a saved choice.
static LANGUAGE: LazyLock<AtomicUsize> = LazyLock::new(|| {
    AtomicUsize::new(
        env_language("FON_LANG")
            .or_else(read_language)
            .or_else(|| env_language("FON_DEFAULT_LANG"))
            .unwrap_or_else(system_language),
    )
});

pub fn current_language_index() -> usize {
    LANGUAGE.load(Ordering::Relaxed)
}

pub fn current_language() -> &'static Language {
    &LANGUAGES[current_language_index()]
}

pub fn is_chinese() -> bool {
    current_language().code == "zh"
}

pub fn tr<'a>(en: &'a str, zh: &'a str) -> &'a str {
    if is_chinese() { zh } else { en }
}

pub fn set_language(code: &str) -> Result<()> {
    let index = language_index(code).ok_or_else(|| {
        let codes: Vec<_> = LANGUAGES.iter().map(|lang| lang.code).collect();
        format!(
            "{} {}",
            tr("Supported languages", "支持的语言"),
            codes.join(", ")
        )
    })?;
    LANGUAGE.store(index, Ordering::Relaxed);
    let dir = state_dir().ok_or(tr("No settings folder.", "找不到设置目录。"))?;
    write_file(&dir.join("language.txt"), &format!("{code}\n"))
}

pub fn write_file(path: &Path, contents: &str) -> Result<()> {
    let dir = path
        .parent()
        .ok_or(tr("No settings folder.", "找不到设置目录。"))?;
    fs::create_dir_all(dir)?;
    // Publish the complete setting at once, without following an existing file link.
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&temp)?;
    let result = (|| {
        file.write_all(contents.as_bytes())?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    Ok(result?)
}

pub fn choose_language(language: &Language) -> String {
    if set_language(language.code).is_err() {
        tr(
            "Could not save. This language applies to this session only.",
            "语言设置无法保存，仅本次有效。",
        )
    } else if env_language("FON_LANG").is_some() {
        tr(
            "Saved. FON_LANG overrides this choice at startup.",
            "语言已保存。启动时 FON_LANG 环境变量优先。",
        )
    } else {
        tr(
            "Language saved. mOne will remember your choice.",
            "语言已保存，下次打开时会记住。",
        )
    }
    .into()
}
