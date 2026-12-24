use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    time::{SystemTime, UNIX_EPOCH},
};

struct Project(PathBuf);

fn ok(out: Output) -> String {
    assert!(out.status.success(), "{out:?}");
    String::from_utf8_lossy(&out.stdout).into()
}

impl Project {
    fn new(name: &str) -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("mOne test {name}-{stamp}"));
        fs::create_dir(&root).unwrap();
        let p = Self(root);
        p.git(&["init", "-q"]);
        fs::write(p.0.join("note.txt"), "original\n").unwrap();
        fs::write(p.0.join(".gitignore"), "*.private\n").unwrap();
        p.git(&["add", "."]);
        p.commit();
        p
    }
    fn git(&self, args: &[&str]) -> String {
        ok(Command::new("git")
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap())
    }
    fn commit(&self) {
        self.git(&[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--no-gpg-sign",
            "-qam",
            "example",
        ]);
    }
    fn command(&self) -> Command {
        // A cross-compiled test runner can point to its native target binary.
        let bin =
            std::env::var_os("FON_TEST_BIN").unwrap_or_else(|| env!("CARGO_BIN_EXE_mOne").into());
        let mut cmd = Command::new(bin);
        cmd.current_dir(&self.0)
            .env_remove("FON_SANDBOX")
            .env_remove("FON_TIMEOUT_SECS");
        cmd
    }
    fn cli(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
    }
    fn work(&self, name: &str) -> PathBuf {
        self.0.join(".fon/tasks").join(name).join("work")
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn gitless_folder_round_trip_and_conflicts() {
    for repository in [false, true] {
        let p = Project::new("no git");
        if !repository {
            fs::remove_dir_all(p.0.join(".git")).unwrap();
        }
        let run = |args: &[&str]| p.command().env("PATH", "").args(args).output().unwrap();
        fs::write(p.0.join(".env"), "private\n").unwrap();
        fs::write(p.0.join("hidden.private"), "hidden\n").unwrap();
        fs::write(p.0.join("blank"), []).unwrap();
        ok(run(&["new", "A"]));
        let a = p.work("A");
        for n in [".env", "hidden.private", ".git", ".fon"] {
            assert!(!a.join(n).exists(), "{n}")
        }
        assert!(!p.0.join(".fon/bases").exists());
        fs::write(a.join("note.txt"), "first\n").unwrap();
        fs::remove_file(a.join("blank")).unwrap();
        fs::create_dir(a.join("目录")).unwrap();
        fs::write(a.join("目录/blank"), []).unwrap();
        fs::write(a.join("目录/binary"), [0, 7, 255]).unwrap();
        ok(run(&["save", "A", "stage"]));
        ok(run(&["fork", "A", "B"]));
        assert!(ok(run(&["diff", "A", "B"])).trim().is_empty());
        fs::write(a.join("note.txt"), "second\n").unwrap();
        let diff = ok(run(&["diff", "A", "B"]));
        assert!(diff.contains("-second") && diff.contains("+first"));
        ok(run(&["compare", "--json", "A", "B"]));
        ok(run(&["load", "stage", "C"]));
        assert_eq!(
            fs::read(p.work("C").join("目录/binary")).unwrap(),
            [0, 7, 255]
        );
        ok(run(&["apply", "C", "--check"]));
        fs::write(p.0.join("note.txt"), "someone else\n").unwrap();
        assert!(!run(&["apply", "C"]).status.success());
        assert!(p.0.join("blank").exists());
        fs::write(p.0.join("note.txt"), "original\n").unwrap();
        ok(run(&["apply", "C"]));
        assert_eq!(fs::read(p.0.join("note.txt")).unwrap(), b"first\n");
        assert_eq!(fs::read(p.0.join("目录/binary")).unwrap(), [0, 7, 255]);
        assert!(p.0.join("目录/blank").exists());
        assert!(!p.0.join("blank").exists());
        assert_eq!(p.0.join(".git").exists(), repository);
        assert_eq!(fs::read(p.0.join(".env")).unwrap(), b"private\n");
        if repository {
            assert_eq!(p.git(&["diff", "--cached", "--name-only"]), "");
        }
    }
}

#[test]
fn language_persists_across_launches_and_overrides_do_not_erase_it() {
    let p = Project::new("language");
    let state = p.0.join("user settings");
    let launch = |args: &[&str], lang: &str| {
        let bin =
            std::env::var_os("FON_TEST_BIN").unwrap_or_else(|| env!("CARGO_BIN_EXE_mOne").into());
        Command::new(bin)
            .current_dir(&p.0)
            .env("FON_STATE_DIR", &state)
            .env("FON_DEFAULT_LANG", "zh")
            .env("FON_LANG", lang)
            .args(args)
            .output()
            .unwrap()
    };
    assert_eq!(ok(launch(&["lang"], "")).trim(), "zh");
    assert!(!state.exists());
    ok(launch(&["lang", "en"], ""));
    assert!(ok(launch(&["--help"], "")).contains("Open the project picker"));
    assert!(ok(launch(&["--help"], "zh-CN")).contains("打开项目首页"));
    assert_eq!(ok(launch(&["lang"], "")).trim(), "en");
    assert!(!launch(&["lang", "unknown"], "").status.success());
    assert_eq!(ok(launch(&["lang"], "")).trim(), "en");
    ok(launch(&["lang", "zh"], ""));
    assert_eq!(ok(launch(&["lang"], "en")).trim(), "en");
    assert_eq!(ok(launch(&["lang"], "")).trim(), "zh");
    fs::write(state.join("language.txt"), "invalid").unwrap();
    assert_eq!(ok(launch(&["lang"], "")).trim(), "zh");
    assert!(!p.0.join(".fon").exists());
}

#[test]
fn fork_carries_changes_and_apply_leaves_index_alone() {
    let p = Project::new("fork");
    fs::write(p.0.join("key.private"), "example").unwrap();
    ok(p.cli(&["new", "A"]));
    let a = p.work("A");
    assert!(!a.join("key.private").exists());
    fs::write(a.join("note.txt"), "first\n").unwrap();
    fs::write(a.join("a.bin"), [0, 1, 255]).unwrap();
    fs::write(a.join("local.private"), "ignored").unwrap();
    ok(p.cli(&["fork", "A", "B"]));
    let b = p.work("B");
    assert!(!b.join("local.private").exists());
    assert_eq!(
        fs::read_to_string(b.join("note.txt")).unwrap().trim(),
        "first"
    );
    fs::remove_file(b.join("note.txt")).unwrap();
    assert!(ok(p.cli(&["diff", "B"])).contains("deleted file"));
    ok(p.cli(&["apply", "B", "--check"]));
    assert!(p.0.join("note.txt").exists());
    ok(p.cli(&["apply", "B"]));
    assert!(!p.0.join("note.txt").exists());
    assert_eq!(fs::read(p.0.join("a.bin")).unwrap(), [0, 1, 255]);
    assert_eq!(
        fs::read_to_string(a.join("note.txt")).unwrap().trim(),
        "first"
    );
    assert!(p.git(&["diff", "--cached"]).is_empty());
}

#[test]
fn protects_dirty_and_advanced_original() {
    let p = Project::new("protect");
    ok(p.cli(&["new", "A"]));
    fs::write(p.work("A").join("note.txt"), "agent").unwrap();
    fs::write(p.0.join("note.txt"), "user").unwrap();
    assert!(!p.cli(&["apply", "A"]).status.success());
    assert!(!p.cli(&["new", "B"]).status.success());
    p.commit();
    assert!(!p.cli(&["apply", "A"]).status.success());
    assert_eq!(fs::read_to_string(p.0.join("note.txt")).unwrap(), "user");
}

#[test]
fn run_uses_copy_and_archive_keeps_files() {
    let p = Project::new("run");
    ok(p.cli(&["new", "A"]));
    assert!(!p.cli(&["new", "A"]).status.success());
    assert!(ok(p.cli(&["list"])).contains("A"));
    ok(p.cli(&["run", "A", "--", "git", "rm", "note.txt"]));
    assert!(p.0.join("note.txt").exists());
    assert!(!p.work("A").join("note.txt").exists());
    assert_ne!(
        p.cli(&[
            "run",
            "A",
            "--",
            "git",
            "rev-parse",
            "--verify",
            "no-such-ref"
        ])
        .status
        .code(),
        Some(0)
    );
    ok(p.cli(&["discard", "A"]));
    assert!(!p.work("A").exists());
    let dest = fs::read_dir(p.0.join(".fon/archive"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(dest.join("work/.gitignore").exists());
}

#[test]
fn invalid_names_never_create_storage() {
    let p = Project::new("invalid");
    for name in [
        "..", "../bad", "a/b", "C:\\", "", ".git", "CoN", "LPT1", "--json",
    ] {
        assert!(!p.cli(&["new", name]).status.success());
    }
    assert!(!p.0.join(".fon").exists());
}

#[test]
fn refuses_to_overwrite_existing_directory() {
    let p = Project::new("reserved");
    fs::create_dir(p.0.join(".fon")).unwrap();
    assert!(!p.cli(&["new", "A"]).status.success());
    assert!(!p.0.join(".fon/.gitignore").exists());
}

#[test]
fn compare_reports_both_results_and_diff_is_directional() {
    let p = Project::new("compare");
    ok(p.cli(&["new", "A"]));
    fs::write(p.work("A").join("note.txt"), "alpha\n").unwrap();
    ok(p.cli(&["fork", "A", "B"]));
    fs::write(p.work("B").join("note.txt"), "bravo\n").unwrap();
    fs::write(p.work("B").join("extra.bin"), [0, 1, 2, 3]).unwrap();
    let out = p.cli(&[
        "compare", "--json", "A", "B", "--", "git", "grep", "bravo", "--", "note.txt",
    ]);
    assert_eq!(out.status.code(), Some(1));
    let base = p.git(&["rev-parse", "HEAD"]);
    let json = String::from_utf8(out.stdout).unwrap();
    let expected = r#"{"base":"BASE","results":[{"name":"A","files":1,"added":1,"removed":1,"exit_code":1},{"name":"B","files":2,"added":1,"removed":1,"exit_code":0}]}"#;
    assert_eq!(json.trim(), expected.replace("BASE", base.trim()));
    let diff = ok(p.cli(&["diff", "A", "B"]));
    assert!(diff.contains("-alpha\n+bravo"), "{diff}");
    assert!(!diff.contains("-original"));
    assert!(ok(p.cli(&["diff", "B", "A"])).contains("-bravo\n+alpha"));
    for (lang, verdict) in [("zh", "通过"), ("en", "PASS")] {
        let comparison = ok(p
            .command()
            .env("FON_LANG", lang)
            .args(["compare", "A", "B", "--", "git", "status", "--short"])
            .output()
            .unwrap());
        assert_eq!(comparison.matches(verdict).count(), 2, "{comparison}");
    }
    assert!(ok(p.cli(&["compare", "--json", "A", "B"])).contains(r#""exit_code":null"#));
    assert_eq!(
        fs::read_to_string(p.0.join("note.txt")).unwrap().trim(),
        "original"
    );
}

#[test]
fn list_and_path_locate_workspaces() {
    let p = Project::new("list");
    assert_eq!(ok(p.cli(&["list", "--json"])).trim(), "[]");
    ok(p.cli(&["new", "try-1"]));
    let json = ok(p.cli(&["list", "--json"]));
    let base = p.git(&["rev-parse", "HEAD"]);
    assert_eq!(
        json.trim(),
        r#"[{"name":"try-1","base":"BASE","path":".fon/tasks/try-1/work"}]"#
            .replace("BASE", base.trim())
    );
    let path = ok(p.cli(&["path", "try-1"]));
    assert_eq!(
        fs::canonicalize(path.trim()).unwrap(),
        p.work("try-1").canonicalize().unwrap()
    );
    assert!(!p.cli(&["path", "missing"]).status.success());
}

#[test]
fn compare_validates_all_names_before_running_checks() {
    let p = Project::new("check");
    ok(p.cli(&["new", "A"]));
    assert!(
        !p.cli(&["compare", "A", "missing", "--", "git", "rm", "note.txt"])
            .status
            .success()
    );
    assert!(p.work("A").join("note.txt").exists());
    assert!(!p.cli(&["compare", "A", "A", "--"]).status.success());
}

#[test]
fn rejects_mixed_bases_and_reserved_changes() {
    let p = Project::new("reserved-change");
    ok(p.cli(&["new", "A"]));
    fs::write(p.0.join("note.txt"), "later\n").unwrap();
    p.commit();
    ok(p.cli(&["new", "B"]));
    assert!(!p.cli(&["fork", "A", "C"]).status.success());
    assert!(!p.cli(&["diff", "A", "B"]).status.success());
    assert!(!p.cli(&["compare", "A", "B"]).status.success());
    let reserved = p.work("B").join(".FoN");
    fs::create_dir(&reserved).unwrap();
    fs::write(reserved.join("unexpected.txt"), "do not transfer").unwrap();
    assert!(!p.cli(&["apply", "B"]).status.success());
    assert!(!p.0.join(".fon/unexpected.txt").exists());
}

#[test]
fn preserves_staged_edits_and_takes_latest_content() {
    let p = Project::new("staged");
    ok(p.cli(&["new", "A"]));
    let path = p.work("A").join("note.txt");
    fs::write(&path, "staged\n").unwrap();
    ok(p.cli(&["run", "A", "--", "git", "add", "note.txt"]));
    fs::write(&path, "latest\n").unwrap();
    assert!(ok(p.cli(&["diff", "A"])).contains("+latest"));
    ok(p.cli(&["apply", "A"]));
    assert_eq!(
        fs::read_to_string(p.0.join("note.txt")).unwrap().trim(),
        "latest"
    );
    assert_eq!(
        ok(p.cli(&["run", "A", "--", "git", "show", ":note.txt"])).trim(),
        "staged"
    );
    assert!(p.git(&["diff", "--cached"]).is_empty());
}

#[test]
fn ignored_local_file_is_not_overwritten() {
    let p = Project::new("collision");
    let key = p.0.join("key.private");
    fs::write(&key, "original").unwrap();
    ok(p.cli(&["new", "A"]));
    fs::write(p.work("A").join(".gitignore"), "").unwrap();
    fs::write(p.work("A").join("key.private"), "replacement").unwrap();
    assert!(!p.cli(&["apply", "A", "--check"]).status.success());
    assert!(!p.cli(&["apply", "A"]).status.success());
    assert_eq!(fs::read_to_string(key).unwrap(), "original");
    assert_eq!(
        fs::read_to_string(p.0.join(".gitignore")).unwrap().trim(),
        "*.private"
    );
}

#[test]
fn demo_runs_real_checks_outside_the_callers_project() {
    let p = Project::new("demo");
    let demo = ok(p
        .command()
        .env("FON_LANG", "en")
        .arg("demo")
        .output()
        .unwrap());
    assert!(demo.contains("FAIL (1)") && demo.contains("PASS"), "{demo}");
    assert!(demo.trim_end().ends_with("name=mOne\ndebug=false"));
    let zh = ok(p
        .command()
        .env("FON_LANG", "zh")
        .arg("demo")
        .output()
        .unwrap());
    for label in [
        "工作区",
        "检查结果",
        "文件数",
        "新增行",
        "删除行",
        "失败 (1)",
        "通过",
    ] {
        assert!(zh.contains(label), "{zh}");
    }
    for label in ["WORKSPACE", "CHECK", "FAIL", "PASS", "FILES", "REMOVED"] {
        assert!(!zh.contains(label), "{zh}");
    }
    assert!(!p.0.join(".fon").exists());
    assert!(p.git(&["status", "--porcelain"]).is_empty());
}

#[test]
fn save_game_restores_exact_files_after_archive_and_new_commits() {
    let p = Project::new("saves");
    ok(p.cli(&["new", "A"]));
    let a = p.work("A");
    fs::write(a.join("note.txt"), "working\n").unwrap();
    ok(p.cli(&["run", "A", "--", "git", "add", "note.txt"]));
    fs::write(a.join("note.txt"), "latest\n").unwrap();
    fs::write(a.join("new.bin"), [0, 1, 0, 255]).unwrap();
    fs::write(a.join("token.private"), "ignored").unwrap();
    let first = ok(p.cli(&["save", "A", "登录完成 v1"]));
    assert!(first.contains("登录完成 v1"));
    fs::write(a.join("note.txt"), "oops\n").unwrap();
    assert!(!p.cli(&["load", "登录完成 v1", "A"]).status.success());
    assert_eq!(fs::read_to_string(a.join("note.txt")).unwrap(), "oops\n");
    assert_eq!(
        ok(p.cli(&["run", "A", "--", "git", "show", ":note.txt"])).trim(),
        "working"
    );
    ok(p.cli(&["discard", "A"]));
    fs::write(p.0.join("note.txt"), "next\n").unwrap();
    p.commit();
    fs::write(p.0.join("note.txt"), "not committed\n").unwrap();
    assert!(ok(p.cli(&["saves"])).contains("登录完成 v1"));
    ok(p.cli(&["load", "登录完成 v1", "B"]));
    assert_eq!(
        fs::read_to_string(p.work("B").join("note.txt"))
            .unwrap()
            .replace("\r\n", "\n"),
        "latest\n"
    );
    assert_eq!(
        fs::read(p.work("B").join("new.bin")).unwrap(),
        [0, 1, 0, 255]
    );
    assert!(!p.work("B").join("token.private").exists());
    assert!(!p.cli(&["apply", "B"]).status.success());
    assert_eq!(
        fs::read_to_string(p.0.join("note.txt")).unwrap(),
        "not committed\n"
    );
}

#[test]
fn repeated_save_titles_keep_both_versions_and_verify_integrity() {
    let p = Project::new("save-ids");
    ok(p.cli(&["new", "A"]));
    assert!(!p.cli(&["save", "A", "   "]).status.success());
    let s = ok(p.cli(&["save", "A", "start"]));
    let first = s.split_whitespace().next().unwrap();
    fs::remove_file(p.work("A").join("note.txt")).unwrap();
    let s = ok(p.cli(&["save", "A", "start"]));
    let second = s.split_whitespace().next().unwrap();
    assert_ne!(first, second);
    assert!(!p.cli(&["load", "start", "B"]).status.success());
    ok(p.cli(&["load", first, "B"]));
    assert!(p.work("B").join("note.txt").exists());
    ok(p.cli(&["load", second, "C"]));
    assert!(!p.work("C").join("note.txt").exists());
    fs::write(
        p.0.join(".fon/saves").join(second).join("changes.patch"),
        "",
    )
    .unwrap();
    assert!(!p.cli(&["load", second, "D"]).status.success());
    assert!(!p.work("D").exists());
    assert!(p.git(&["status", "--porcelain"]).is_empty());
}

#[test]
fn assistant_command_runs_inside_copy_and_can_recover_from_auto_save() {
    let p = Project::new("agent");
    ok(p.cli(&["new", "A"]));
    assert!(!p.cli(&["agent", "A", "./fake"]).status.success());
    assert!(!p.0.join(".fon/saves").exists());
    fs::write(p.work("A").join("note.txt"), "before agent\n").unwrap();
    ok(p.cli(&["agent", "A", "git", "--", "mv", "note.txt", "result.txt"]));
    assert!(p.work("A").join("result.txt").exists());
    assert!(p.0.join("note.txt").exists());
    let list = ok(p.cli(&["saves"]));
    let id = list.split_whitespace().next().unwrap();
    ok(p.cli(&["load", id, "B"]));
    assert_eq!(
        fs::read_to_string(p.work("B").join("note.txt"))
            .unwrap()
            .replace("\r\n", "\n"),
        "before agent\n"
    );
    assert!(!p.work("B").join("result.txt").exists());
    assert!(
        !p.cli(&["agent", "A", "git", "--", "unknown-command"])
            .status
            .success()
    );
    assert_eq!(ok(p.cli(&["saves"])).lines().count(), 2);
}

#[test]
fn distinguishes_an_empty_repository_from_git_access_errors() {
    let p = Project::new("no head");
    let empty = p.0.join("empty");
    fs::create_dir(&empty).unwrap();
    p.git(&["init", "-q", "empty"]);
    let create = |path: &std::path::Path| {
        let output = p
            .command()
            .current_dir(path)
            .env("FON_LANG", "zh")
            .args(["new", "A"])
            .output()
            .unwrap();
        assert!(!output.status.success());
        String::from_utf8(output.stderr).unwrap()
    };
    assert!(create(&empty).contains("请先提交一次"));
    let invalid = p.0.join("invalid");
    fs::create_dir(&invalid).unwrap();
    fs::write(invalid.join(".git"), "not a git directory").unwrap();
    let message = create(&invalid);
    assert!(
        message.contains("Git") && !message.contains("请先提交一次"),
        "{message}"
    );
}

#[test]
fn unable_to_save_blocks_the_assistant_before_it_can_edit() {
    let p = Project::new("blocked save");
    ok(p.cli(&["new", "A"]));
    fs::write(p.0.join(".fon/saves"), "blocked").unwrap();
    for (lang, expected) in [("en", "Assistant not started"), ("zh", "未启动助手")] {
        let out = p
            .command()
            .env("FON_LANG", lang)
            .args(["agent", "A", "git", "--", "mv", "note.txt", "launched.txt"])
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(expected),
            "{out:?}"
        );
        assert!(p.work("A").join("note.txt").is_file());
        assert!(!p.work("A").join("launched.txt").exists());
        assert_eq!(
            fs::read_to_string(p.0.join(".fon/saves")).unwrap(),
            "blocked"
        );
    }
}

#[test]
fn timeline_distinguishes_titles_and_remains_compatible_with_legacy_saves() {
    let p = Project::new("timeline");
    ok(p.cli(&["new", "A"]));
    let old = ok(p.cli(&["save", "A", "启动前 git"]));
    let id = old.split_whitespace().next().unwrap();
    fs::remove_file(p.0.join(".fon/saves").join(id).join("reason")).unwrap();
    ok(p.cli(&["save", "A", "Before git"]));
    ok(p.cli(&["agent", "A", "git", "--", "mv", "note.txt", "result.txt"]));
    for (lang, labels) in [
        (
            "en",
            [
                "Before AI · git",
                "Manual · Before git",
                "Legacy · 启动前 git",
            ],
        ),
        (
            "zh",
            ["AI 动手前 · git", "手动 · Before git", "旧版 · 启动前 git"],
        ),
    ] {
        let list = ok(p
            .command()
            .env("FON_LANG", lang)
            .arg("saves")
            .output()
            .unwrap());
        assert_eq!(list.lines().count(), labels.len());
        for (line, label) in list.lines().zip(labels) {
            assert!(line.contains(label), "{line}");
            assert!(
                line.split_whitespace()
                    .nth(3)
                    .is_some_and(|date| date.len() == 10 && date.contains('-'))
            );
        }
    }
    ok(p.cli(&["load", id, "B"]));
    assert!(p.work("B").join("note.txt").is_file());
    assert!(p.work("A").join("result.txt").is_file());
    assert!(p.git(&["status", "--porcelain"]).is_empty());
}

#[test]
fn sandbox_invalid_setting_or_unavailable_program_fails_closed() {
    let p = Project::new("sandbox-closed");
    ok(p.cli(&["new", "A"]));
    let out = p
        .command()
        .env("FON_SANDBOX", "typo")
        .args(["run", "A", "--", "git", "rm", "note.txt"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("FON_SANDBOX"));
    assert!(p.work("A").join("note.txt").exists());
    let out = p.cli(&["--sandbox", "run", "A", "--", "mOne-missing-tool-123"]);
    assert!(!out.status.success());
    assert_no_scratch(&p);
}

fn assert_no_scratch(p: &Project) {
    for name in ["A", "B"] {
        let work = p.work(name);
        if work.exists() {
            assert!(fs::read_dir(work.parent().unwrap()).unwrap().all(|e| {
                !e.unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".sandbox-")
            }));
        }
    }
}

fn script<'a>(windows: &'a str, linux: &'a str) -> Vec<&'a str> {
    if cfg!(windows) {
        // Use .NET primitives in these scripts. PowerShell cmdlet discovery
        // can try to inspect parent directories denied to an AppContainer.
        vec![
            "powershell.exe",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            windows,
        ]
    } else {
        vec!["/bin/bash", "-c", linux]
    }
}

#[test]
fn connector_key_stays_out_of_project_and_agent_environments() {
    let p = Project::new("connector credential");
    ok(p.cli(&["new", "A"]));
    let probe = script(
        "if ($env:FON_OPENAI_API_KEY) {exit 23}",
        "test -z \"$FON_OPENAI_API_KEY\"",
    );
    for command in [
        vec!["run", "A", "--", probe[0]],
        vec!["agent", "A", probe[0], "--"],
    ] {
        ok(p.command()
            .env("FON_OPENAI_API_KEY", "synthetic")
            .args(command)
            .args(&probe[1..])
            .output()
            .unwrap());
    }
}

#[test]
fn relay_is_scoped_ordered_and_survives_only_the_correct_workspace() {
    let p = Project::new("relay");
    let other = Project::new("other");
    for project in [&p, &other] {
        ok(project.cli(&["new", "A"]));
        ok(project.cli(&["new", "B"]));
    }
    ok(p.cli(&["new", "C"]));
    let payload = r#"提示 "quote" \path $(touch EXECUTED) & echo 1 > EXECUTED"#;
    assert_eq!(ok(p.cli(&["send", "A", "B", payload])).trim(), "1");
    ok(p.cli(&["share", "A", "price", "old"]));
    ok(p.cli(&["share", "B", "price", "new"]));
    let nested = p.work("A").join("nested");
    fs::create_dir(&nested).unwrap();
    ok(p.command()
        .current_dir(&nested)
        .args(["send", "B", "follow-up"])
        .output()
        .unwrap());
    assert!(
        !p.command()
            .current_dir(&nested)
            .args(["send", "C", "B", "forged"])
            .output()
            .unwrap()
            .status
            .success()
    );
    let all = ok(p.cli(&["context", "B"]));
    assert!(
        all.contains(r#""seq":1,"from":"A""#) && all.contains(r#"\"quote\" \\path"#),
        "{all}"
    );
    assert!(all.contains(r#""price":{"seq":3,"from":"B""#) && !all.contains("\"old\""));
    assert!(all.find("quote").unwrap() < all.find("follow-up").unwrap());
    let after = ok(p.cli(&["context", "B", "--after", "1"]));
    assert!(!after.contains("quote") && after.contains("follow-up") && after.contains("new"));
    let third = ok(p.cli(&["context", "C"]));
    assert!(third.contains(r#""messages":[]"#) && third.contains("price"));
    let foreign = ok(other.cli(&["context", "B"]));
    assert!(!foreign.contains("price") && !foreign.contains("follow-up"));
    assert_ne!(foreign.split('"').nth(5), all.split('"').nth(5));
    let output = ok(p
        .command()
        .args(["run", "B", "--"])
        .args(script(
            "[Console]::Write($env:FON_CONTEXT)",
            r#"printf '%s' "$FON_CONTEXT""#,
        ))
        .output()
        .unwrap());
    assert!(output.contains("EXECUTED"));
    assert!(!p.work("B").join("EXECUTED").exists());
    ok(p.command()
        .env("FON_CONTEXT", "parent")
        .env("FON_OUTBOX", "parent")
        .args(["compare", "--json", "A", "B", "--"])
        .args(script(
            "if ($env:FON_CONTEXT -or $env:FON_OUTBOX -or $env:FON_CLI) {exit 25}",
            r#"test -z "$FON_CONTEXT$FON_OUTBOX$FON_CLI""#,
        ))
        .output()
        .unwrap());
    ok(p.cli(&["discard", "B"]));
    ok(p.cli(&["new", "B"]));
    let replaced = ok(p.cli(&["context", "B"]));
    assert!(replaced.contains(r#""messages":[]"#) && replaced.contains("price"));
    assert!(!p.work("B").join("EXECUTED").exists());
    assert!(p.git(&["status", "--porcelain"]).is_empty());
}

#[test]
fn relay_concurrent_writers_never_replace_records() {
    let p = Project::new("parallel relay");
    for name in ["A", "B", "C"] {
        ok(p.cli(&["new", name]));
    }
    let children = (0..16)
        .map(|i| {
            let name = if i % 2 == 0 { "A" } else { "C" };
            p.command()
                .args(["send", name, "B", &format!("post-{i:02}")])
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect::<Vec<_>>();
    let mut seqs = children
        .into_iter()
        .map(|c| {
            ok(c.wait_with_output().unwrap())
                .trim()
                .parse::<usize>()
                .unwrap()
        })
        .collect::<Vec<_>>();
    seqs.sort_unstable();
    assert_eq!(seqs, (1..=16).collect::<Vec<_>>());
    let result = ok(p.cli(&["context", "B"]));
    let mut previous = 0;
    for n in 1..=16 {
        let offset = result.find(&format!("\"seq\":{n},")).unwrap();
        assert!(offset > previous);
        previous = offset;
        assert_eq!(result.matches(&format!("post-{:02}", n - 1)).count(), 1);
    }
}

#[test]
fn relay_rejects_unsafe_input_and_limits_launch_snapshot() {
    let p = Project::new("relay validation");
    for name in ["A", "B"] {
        ok(p.cli(&["new", name]));
    }
    for args in [
        ["send", "A", "../B", "escape"],
        ["send", "unknown", "B", "spoof"],
        ["send", "A", "B", "line\nsend A more"],
        ["send", "A", "B", "\x1b[2J"],
        ["send", "A", "B", "OPENAI_API_KEY=test-value"],
        ["share", "A", "token", "test-value"],
        ["share", "A", "__proto__", "oops"],
        ["share", "A", "x", "   "],
        ["share", "A", "x", "-----BEGIN RSA PRIVATE KEY-----"],
        ["send", "A", "B", &"x".repeat(2049)],
    ] {
        let output = p.cli(&args);
        assert!(!output.status.success(), "{args:?}");
        assert!(!String::from_utf8_lossy(&output.stderr).contains("test-value"));
    }
    assert!(ok(p.cli(&["context", "B"])).contains(r#""cursor":0"#));
    for i in 0..8 {
        ok(p.cli(&["send", "A", "B", &format!("item-{i}-{}", "a".repeat(2000))]));
    }
    let mut cmd = p.command();
    let out = ok(cmd
        .args(["run", "B", "--"])
        .args(script(
            "[Console]::Write($env:FON_CONTEXT)",
            r#"printf '%s' "$FON_CONTEXT""#,
        ))
        .output()
        .unwrap());
    assert!(
        out.contains(r#""truncated":true"#)
            && out.len() <= 12288
            && out.contains("item-7-")
            && !out.contains("item-0-")
    );
    let full = ok(p.cli(&["context", "B"]));
    assert!(full.contains("item-0-") && full.contains("item-7-"));
    fs::write(p.0.join(".fon/relay/1/data"), "broken").unwrap();
    assert!(!p.cli(&["context", "B"]).status.success());
}

fn agent_handoff(sandbox: bool) {
    let p = Project::new("agent relay");
    for name in ["A", "B"] {
        ok(p.cli(&["new", name]));
    }
    let execute = |name: &str, win: &str, linux: &str| {
        let mut cmd = p.command();
        if sandbox {
            cmd.arg("--sandbox");
        }
        let args = script(win, linux);
        cmd.env("FON_CONTEXT", "stale-parent")
            .env("FON_TEST_KEY", "never-collect-this")
            .args(["agent", name, args[0], "--"])
            .args(&args[1..])
            .output()
            .unwrap()
    };
    let fail = execute(
        "A",
        r#"[IO.File]::WriteAllText($env:FON_OUTBOX,'send B failed'); exit 7"#,
        r#"echo 'send B failed' > "$FON_OUTBOX"; exit 7"#,
    );
    assert_eq!(fail.status.code(), Some(7), "{fail:?}");
    let bad = execute(
        "A",
        r#"[IO.File]::WriteAllText($env:FON_OUTBOX,'share token never-collect-this')"#,
        r#"echo 'share token never-collect-this' > "$FON_OUTBOX""#,
    );
    assert!(!bad.status.success());
    ok(execute(
        "A",
        r#"[IO.File]::WriteAllText($env:FON_OUTBOX,'share limit 5000'); [Console]::Write('private-log')"#,
        r#"echo 'share limit 5000' > "$FON_OUTBOX"; echo private-log"#,
    ));
    ok(execute(
        "A",
        r#"[IO.File]::WriteAllText($env:FON_OUTBOX,'send B inclusive'); [IO.File]::WriteAllText('only-A.txt','private-file')"#,
        r#"echo 'send B inclusive' > "$FON_OUTBOX"; echo private-file > only-A.txt"#,
    ));
    ok(execute(
        "B",
        r#"
        $s=$env:FON_CONTEXT
        if (!$s.Contains('"value":"inclusive"') -or !$s.Contains('"from":"A"') -or !$s.Contains('"limit":{')) {exit 12}
        $m=[regex]::Match($s,'"value":"([0-9]+)"')
        if (!$m.Success) {exit 13}
        [IO.File]::WriteAllText('result.txt',([int]$m.Groups[1].Value+1).ToString())
        [IO.File]::WriteAllText($env:FON_OUTBOX,'send A applied')"#,
        r#"
        [[ $FON_CONTEXT == *'"value":"inclusive"'* && $FON_CONTEXT == *'"from":"A"'* && $FON_CONTEXT == *'"limit":{'* ]] || exit 12
        pattern='"value":"([0-9]+)"'
        [[ $FON_CONTEXT =~ $pattern ]] || exit 13
        printf '%d' "$((10#${BASH_REMATCH[1]}+1))" > result.txt
        echo 'send A applied' > "$FON_OUTBOX""#,
    ));
    assert_eq!(
        fs::read_to_string(p.work("B").join("result.txt")).unwrap(),
        "5001"
    );
    assert!(!p.work("A").join("result.txt").exists());
    assert!(!p.work("B").join("only-A.txt").exists());
    assert!(p.work("A").join("only-A.txt").is_file());
    for name in ["A", "B"] {
        let data = ok(p.cli(&["context", name]));
        assert!(data.contains(r#""cursor":3"#), "{data}");
        assert_eq!(data.contains("applied"), name == "A");
        for leak in [
            "private-file",
            "private-log",
            "never-collect-this",
            "failed",
            "stale-parent",
        ] {
            assert!(!data.contains(leak), "{data}");
        }
        assert!(!ok(p.cli(&["diff", name])).contains(".fon-out-"));
    }
    assert!(p.git(&["status", "--porcelain"]).is_empty());
}

#[test]
fn agent_uses_another_agents_data_automatically() {
    agent_handoff(false);
}

#[test]
#[ignore = "needs Windows AppContainer or Linux bubblewrap with user namespaces"]
fn sandbox_relay_handoff_uses_only_explicit_messages() {
    agent_handoff(true);
}

#[test]
#[ignore = "needs Windows AppContainer or Linux bubblewrap with user namespaces"]
fn sandbox_relay_timeout_does_not_publish() {
    let p = Project::new("relay timeout");
    ok(p.cli(&["new", "A"]));
    let out = p.command().args(["--timeout","1","run","A","--"]).args(script(
        "[IO.File]::WriteAllText($env:FON_OUTBOX,'share result early'); [Threading.Thread]::Sleep(15000)",
        r#"echo 'share result early' > "$FON_OUTBOX"; sleep 15"#)).output().unwrap();
    assert_eq!(out.status.code(), Some(124), "{out:?}");
    assert!(ok(p.cli(&["context", "A"])).contains(r#""cursor":0"#));
}

#[test]
fn relay_rejects_linked_records() {
    let p = Project::new("relay links");
    ok(p.cli(&["new", "A"]));
    ok(p.cli(&["share", "A", "answer", "42"]));
    fs::hard_link(p.0.join(".fon/relay/1/data"), p.0.join("linked")).unwrap();
    assert!(!p.cli(&["context", "A"]).status.success());
}

#[test]
fn sandbox_rejects_invalid_limits_before_execution() {
    let p = Project::new("invalid-limit");
    ok(p.cli(&["new", "A"]));
    for value in ["", "0", "1.5", "-1", "86401", "overflow"] {
        let out = p.cli(&[
            "--timeout",
            value,
            "run",
            "A",
            "--",
            "git",
            "rm",
            "note.txt",
        ]);
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("--timeout"));
    }
    let out = p
        .command()
        .env("FON_SANDBOX", "1")
        .env("FON_TIMEOUT_SECS", "0")
        .args(["run", "A", "--", "git", "rm", "note.txt"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("FON_TIMEOUT_SECS"));
    assert!(p.work("A").join("note.txt").exists());
    assert_no_scratch(&p);
}

#[test]
#[ignore = "needs Windows AppContainer or Linux bubblewrap with user namespaces"]
fn sandbox_protects_tracked_and_local_files_and_freezes_git_rules() {
    let p = Project::new("sensitive");
    fs::create_dir_all(p.0.join("config/.ssh")).unwrap();
    for name in [".env", "config/.ssh/config", "config/key.PEM"] {
        fs::write(p.0.join(name), "fixture").unwrap();
    }
    p.git(&["add", "-f", "--", ".env", "config"]);
    p.commit();
    ok(p.cli(&["new", "A"]));
    let work = p.work("A");
    fs::write(work.join("config/.ENV.local"), "local").unwrap();
    fs::write(work.join("local.private"), "ignored").unwrap();
    fs::write(work.join(".env"), "latest").unwrap();
    let run = |win: &str, linux: &str| {
        p.command()
            .args(["--sandbox", "run", "A", "--"])
            .args(script(win, linux))
            .output()
            .unwrap()
    };
    let check = || {
        run(
            r#"foreach ($p in '.env','config/.ssh/config','config/key.PEM','config/.ENV.local','local.private') { if ([IO.File]::Exists($p)) { exit 5 } }; [IO.File]::WriteAllText('note.txt','ok')"#,
            r#"for f in .env config/.ssh/config config/key.PEM config/.ENV.local local.private; do if test -e "$f"; then exit 5; fi; done; printf ok > note.txt"#,
        )
    };
    ok(check());
    for (win, linux, expected) in [
        (
            "[IO.File]::WriteAllText('.env','bad')",
            "echo bad > .env",
            "Protected path",
        ),
        (
            "[IO.File]::Delete('.gitignore')",
            "rm .gitignore",
            ".gitignore",
        ),
        (
            "[IO.Directory]::CreateDirectory('sub'); [IO.File]::WriteAllText('sub/.gitattributes','* filter=example')",
            "mkdir sub; echo '* filter=example' > sub/.gitattributes",
            ".gitattributes",
        ),
    ] {
        let out = p
            .command()
            .env("FON_LANG", "en")
            .args(["--sandbox", "run", "A", "--"])
            .args(script(
                &format!("[IO.File]::WriteAllText('note.txt','bad'); {win}"),
                &format!("echo bad > note.txt; {linux}"),
            ))
            .output()
            .unwrap();
        assert!(!out.status.success(), "{out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(expected),
            "{out:?}"
        );
        assert_eq!(fs::read_to_string(work.join("note.txt")).unwrap(), "ok");
    }
    ok(check());
    for (path, text) in [
        (".env", "latest"),
        ("config/.ssh/config", "fixture"),
        ("config/key.PEM", "fixture"),
        ("config/.ENV.local", "local"),
        ("local.private", "ignored"),
    ] {
        assert_eq!(fs::read_to_string(work.join(path)).unwrap(), text);
    }
    assert_eq!(fs::read_to_string(p.0.join(".env")).unwrap(), "fixture");
    assert!(!work.join("sub/.gitattributes").exists());
    fs::write(work.join(".gitattributes"), "note.txt filter=fixture\n").unwrap();
    let filtered = p
        .command()
        .env("FON_LANG", "en")
        .args(["--sandbox", "run", "A", "--", "git", "--version"])
        .output()
        .unwrap();
    assert!(!filtered.status.success());
    assert!(
        String::from_utf8_lossy(&filtered.stderr).contains("filter attributes"),
        "{filtered:?}"
    );
    assert_no_scratch(&p);
}

#[test]
#[ignore = "needs Windows AppContainer or Linux bubblewrap with user namespaces"]
fn sandbox_timeout_discards_edits_and_continues_comparison() {
    let p = Project::new("timeout");
    ok(p.cli(&["new", "A"]));
    ok(p.cli(&["new", "B"]));
    let slow = script(
        "[IO.File]::WriteAllText('note.txt','bad'); [Threading.Thread]::Sleep(15000)",
        "echo bad > note.txt; sleep 15",
    );
    let start = std::time::Instant::now();
    let out = p
        .command()
        .env("FON_LANG", "en")
        .env("FON_TIMEOUT_SECS", "300")
        .args(["--timeout", "1", "run", "A", "--"])
        .args(slow)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(124), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("timed out"),
        "{out:?}"
    );
    assert!(start.elapsed().as_secs() < 15);
    assert_no_scratch(&p);
    let out = p
        .command()
        .env("FON_TIMEOUT_SECS", "3")
        .args(["--sandbox", "compare", "--json", "A", "B", "--"])
        .args(script(
            "if ($env:FON_TASK -eq 'A') { [Threading.Thread]::Sleep(15000) }",
            "if test \"$FON_TASK\" = A; then sleep 15; fi",
        ))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let report = String::from_utf8_lossy(&out.stdout);
    assert!(
        report.contains("\"exit_code\":124") && report.contains("\"exit_code\":0"),
        "{out:?}"
    );
    assert!(ok(p.cli(&["diff", "A"])).is_empty());
    assert_no_scratch(&p);
}

#[test]
#[ignore = "needs Windows AppContainer or Linux bubblewrap with user namespaces"]
fn sandbox_gitless_copy_accepts_only_safe_successful_edits() {
    let p = Project::new("no-git-sandbox");
    fs::remove_dir_all(p.0.join(".git")).unwrap();
    ok(p.command()
        .env("PATH", "")
        .args(["new", "A"])
        .output()
        .unwrap());
    let tools = p.0.join(".fon/tools-only");
    fs::create_dir(&tools).unwrap();
    #[cfg(unix)]
    {
        let bwrap = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|p| p.join("bwrap"))
            .find(|p| p.is_file())
            .unwrap();
        std::os::unix::fs::symlink(bwrap, tools.join("bwrap")).unwrap();
    }
    #[cfg(windows)]
    let tools = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        .join("System32/WindowsPowerShell/v1.0");
    let run = |win: &str, linux: &str| {
        p.command()
            .env("PATH", &tools)
            .args(["--sandbox", "run", "A", "--"])
            .args(script(win, linux))
            .output()
            .unwrap()
    };
    ok(run(
        "[IO.File]::WriteAllText('note.txt','safe')",
        "printf safe > note.txt",
    ));
    assert_eq!(fs::read(p.work("A").join("note.txt")).unwrap(), b"safe");
    assert!(
        !run(
            "[IO.File]::WriteAllText('note.txt','bad');[IO.File]::WriteAllText('.env','x')",
            "echo bad > note.txt; echo x > .env"
        )
        .status
        .success()
    );
    assert_eq!(fs::read(p.work("A").join("note.txt")).unwrap(), b"safe");
    assert_eq!(fs::read(p.0.join("note.txt")).unwrap(), b"original\n");
    assert_no_scratch(&p);
}

#[test]
#[ignore = "needs Windows AppContainer or Linux bubblewrap with user namespaces"]
fn sandbox_isolates_files_secrets_and_network_and_imports_only_the_patch() {
    let p = Project::new("sandbox-access");
    ok(p.cli(&["new", "A"]));
    ok(p.cli(&["new", "B"]));
    fs::write(p.work("A").join("local.private"), "secret").unwrap();
    fs::write(p.work("A").join("edit.txt"), "pending").unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let root = p.0.display().to_string().replace('\'', "''");
    let win = format!(
        r#"
        $ErrorActionPreference = 'Stop'
        if ($env:FON_SENTINEL -or $env:FON_TASK -ne 'A' -or !$env:FON_BASE) {{ exit 10 }}
        if ([IO.Directory]::Exists('.git') -or [IO.File]::Exists('local.private')) {{ exit 11 }}
        try {{ [IO.File]::ReadAllText('{root}\note.txt'); exit 12 }} catch {{}}
        try {{ [IO.File]::WriteAllText('{root}\.fon\tasks\B\work\denied.txt','x'); exit 13 }} catch {{}}
        $tcp = [Net.Sockets.TcpClient]::new()
        try {{ $tcp.Connect('127.0.0.1', {port}); exit 14 }} catch {{}}
        if ([IO.File]::ReadAllText('edit.txt') -ne 'pending') {{ exit 15 }}
        [IO.File]::WriteAllText("$env:TEMP\scratch",'temp')
        [IO.File]::WriteAllText('edited file.txt','ok')
        [IO.File]::Delete('note.txt')
    "#
    );
    let linux = format!(
        r#"
        set -eu
        if printenv FON_SENTINEL; then exit 10; fi
        test "$FON_TASK" = A && test -n "$FON_BASE" || exit 11
        test ! -e .git && test ! -e local.private || exit 12
        test ! -r '{root}/note.txt' || exit 13
        if echo x > '{root}/.fon/tasks/B/work/denied.txt'; then exit 14; fi
        if echo x > /dev/tcp/127.0.0.1/{port}; then exit 15; fi
        test "$(cat edit.txt)" = pending
        echo temp > "$TMPDIR/scratch"
        printf ok > 'edited file.txt'
        rm note.txt
    "#
    );
    let out = p
        .command()
        .env("FON_SENTINEL", "must not leak")
        .env("FON_SANDBOX", "1")
        .args(["run", "A", "--"])
        .args(script(&win, &linux))
        .output()
        .unwrap();
    ok(out);
    assert_eq!(
        fs::read_to_string(p.work("A").join("edited file.txt")).unwrap(),
        "ok"
    );
    assert!(!p.work("A").join("note.txt").exists());
    assert!(!p.work("B").join("denied.txt").exists());
    assert!(p.0.join("note.txt").exists());
    assert!(!p.0.join("edited file.txt").exists());
    assert_no_scratch(&p);
}

#[test]
#[ignore = "needs Windows AppContainer or Linux bubblewrap with user namespaces"]
fn sandbox_checks_agent_save_failure_rollback_and_reserved_paths() {
    let p = Project::new("sandbox-agent");
    ok(p.cli(&["new", "A"]));
    ok(p.cli(&["new", "B"]));
    let run = |args: &[&str], win: &str, linux: &str| {
        let script = script(win, linux);
        let mut cmd = p.command();
        cmd.arg("--sandbox").args(args);
        if args.first() == Some(&"agent") {
            cmd.args([script[0], "--"]).args(&script[1..]);
        } else {
            cmd.arg("--").args(script);
        }
        cmd.output().unwrap()
    };
    let id = ok(run(
        &["agent", "A"],
        "[Console]::WriteLine($env:FON_SAVE)",
        "echo $FON_SAVE",
    ));
    let saves = ok(p.cli(&["saves"]));
    assert_eq!(saves.split_whitespace().next().unwrap(), id.trim());
    let out = run(
        &["compare", "--json", "A", "B"],
        "[Console]::WriteLine('hidden'); if ($env:FON_TASK -eq 'B') { exit 7 }",
        "echo hidden; if test $FON_TASK = B; then exit 7; fi",
    );
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let json = String::from_utf8(out.stdout).unwrap();
    assert!(
        json.contains("\"exit_code\":0")
            && json.contains("\"exit_code\":7")
            && !json.contains("hidden"),
        "{json}"
    );
    let out = run(
        &["run", "A"],
        "[IO.File]::WriteAllText('note.txt','bad'); exit 9",
        "echo bad > note.txt; exit 9",
    );
    assert_eq!(out.status.code(), Some(9), "{out:?}");
    let out = run(
        &["run", "A"],
        "[IO.File]::WriteAllText('note.txt','bad'); [IO.File]::WriteAllText('.git','unsafe')",
        "echo bad > note.txt; echo unsafe > .git",
    );
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(".git"),
        "{out:?}"
    );
    assert_eq!(
        fs::read_to_string(p.work("A").join("note.txt"))
            .unwrap()
            .trim(),
        "original"
    );
    assert!(ok(p.cli(&["diff", "A"])).is_empty());
    assert_no_scratch(&p);
}
