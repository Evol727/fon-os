use crate::Result;
use std::{
    env, fs,
    io::Write,
    path::PathBuf,
    sync::{
        LazyLock,
        atomic::{AtomicBool, Ordering},
    },
};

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

fn read_language() -> Option<String> {
    let path = state_dir()?.join("language.txt");
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 16 {
        return None;
    }
    let code = fs::read_to_string(path).ok()?;
    matches!(code.trim(), "en" | "zh").then(|| code.trim().to_string())
}

fn env_language(key: &str) -> Option<String> {
    env::var(key).ok().filter(|s| !s.trim().is_empty())
}

#[cfg(windows)]
fn system_chinese() -> bool {
    // Explorer starts executables without a POSIX locale, and terminal
    // launchers frequently inject a neutral C.UTF-8 locale on Chinese systems.
    fon_appcontainer::chinese_display_language()
}

#[cfg(not(windows))]
fn system_chinese() -> bool {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(env_language)
        .is_some_and(|s| chinese_locale(&s))
}

fn chinese_locale(s: &str) -> bool {
    s.trim()
        .split(['-', '_', '.', '@'])
        .next()
        .is_some_and(|lang| lang.eq_ignore_ascii_case("zh"))
}

// Explicit overrides are temporary. A launcher default must never hide a saved choice.
static CHINESE: LazyLock<AtomicBool> = LazyLock::new(|| {
    let language = env_language("FON_LANG")
        .or_else(read_language)
        .or_else(|| env_language("FON_DEFAULT_LANG"));
    AtomicBool::new(
        language
            .as_deref()
            .map_or_else(system_chinese, chinese_locale),
    )
});

pub fn is_chinese() -> bool {
    CHINESE.load(Ordering::Relaxed)
}

pub fn tr<'a>(en: &'a str, zh: &'a str) -> &'a str {
    if is_chinese() { zh } else { en }
}

pub fn set_language(code: &str) -> Result<()> {
    let chinese = match code {
        "zh" => true,
        "en" => false,
        _ => return Err(tr("Choose en or zh.", "请选择 en 或 zh。").into()),
    };
    CHINESE.store(chinese, Ordering::Relaxed);
    let dir = state_dir().ok_or(tr("No settings folder.", "找不到设置目录。"))?;
    fs::create_dir_all(&dir)?;
    let path = dir.join("language.txt");
    // Publish the complete setting at once, without following an existing file link.
    let temp = dir.join(format!(".language-{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&temp)?;
    let result = (|| {
        writeln!(file, "{code}")?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    Ok(result?)
}

pub fn toggle_language() -> String {
    let code = tr("zh", "en");
    if set_language(code).is_err() {
        tr(
            "Language changed for this session only. Could not save.",
            "已切换语言，设置无法保存，仅本次有效。",
        )
    } else if env_language("FON_LANG").is_some() {
        tr(
            "Saved. FON_LANG overrides this choice at startup.",
            "语言已保存。启动时 FON_LANG 环境变量优先。",
        )
    } else {
        tr(
            "English selected. Fon will remember your choice.",
            "已切换为简体中文，下次打开时会记住。",
        )
    }
    .into()
}
