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
        let root = std::env::temp_dir().join(format!("fon test {name}-{stamp}"));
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
            std::env::var_os("FON_TEST_BIN").unwrap_or_else(|| env!("CARGO_BIN_EXE_fon").into());
        let mut cmd = Command::new(bin);
        cmd.current_dir(&self.0)
            .env_remove("FON_SANDBOX")
            .env_remove("FON_TIMEOUT_SECS");
        cmd
    }
    fn fon(&self, args: &[&str]) -> Output {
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
fn language_persists_across_launches_and_overrides_do_not_erase_it() {
    let p = Project::new("language");
    let state = p.0.join("user settings");
    let launch = |args: &[&str], lang: &str| {
        let bin =
            std::env::var_os("FON_TEST_BIN").unwrap_or_else(|| env!("CARGO_BIN_EXE_fon").into());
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
    ok(p.fon(&["new", "A"]));
    let a = p.work("A");
    assert!(!a.join("key.private").exists());
    fs::write(a.join("note.txt"), "first\n").unwrap();
    fs::write(a.join("a.bin"), [0, 1, 255]).unwrap();
    fs::write(a.join("local.private"), "ignored").unwrap();
    ok(p.fon(&["fork", "A", "B"]));
    let b = p.work("B");
    assert!(!b.join("local.private").exists());
    assert_eq!(
        fs::read_to_string(b.join("note.txt")).unwrap().trim(),
        "first"
    );
    fs::remove_file(b.join("note.txt")).unwrap();
    assert!(ok(p.fon(&["diff", "B"])).contains("deleted file"));
    ok(p.fon(&["apply", "B", "--check"]));
    assert!(p.0.join("note.txt").exists());
    ok(p.fon(&["apply", "B"]));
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
    ok(p.fon(&["new", "A"]));
    fs::write(p.work("A").join("note.txt"), "agent").unwrap();
    fs::write(p.0.join("note.txt"), "user").unwrap();
    assert!(!p.fon(&["apply", "A"]).status.success());
    assert!(!p.fon(&["new", "B"]).status.success());
    p.commit();
    assert!(!p.fon(&["apply", "A"]).status.success());
    assert_eq!(fs::read_to_string(p.0.join("note.txt")).unwrap(), "user");
}

#[test]
fn run_uses_copy_and_archive_keeps_files() {
    let p = Project::new("run");
    ok(p.fon(&["new", "A"]));
    assert!(!p.fon(&["new", "A"]).status.success());
    assert!(ok(p.fon(&["list"])).contains("A"));
    ok(p.fon(&["run", "A", "--", "git", "rm", "note.txt"]));
    assert!(p.0.join("note.txt").exists());
    assert!(!p.work("A").join("note.txt").exists());
    assert_ne!(
        p.fon(&[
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
    ok(p.fon(&["discard", "A"]));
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
        assert!(!p.fon(&["new", name]).status.success());
    }
    assert!(!p.0.join(".fon").exists());
}

#[test]
fn refuses_to_overwrite_existing_directory() {
    let p = Project::new("reserved");
    fs::create_dir(p.0.join(".fon")).unwrap();
    assert!(!p.fon(&["new", "A"]).status.success());
    assert!(!p.0.join(".fon/.gitignore").exists());
}

#[test]
fn compare_reports_both_results_and_diff_is_directional() {
    let p = Project::new("compare");
    ok(p.fon(&["new", "A"]));
    fs::write(p.work("A").join("note.txt"), "alpha\n").unwrap();
    ok(p.fon(&["fork", "A", "B"]));
    fs::write(p.work("B").join("note.txt"), "bravo\n").unwrap();
    fs::write(p.work("B").join("extra.bin"), [0, 1, 2, 3]).unwrap();
    let out = p.fon(&[
        "compare", "--json", "A", "B", "--", "git", "grep", "bravo", "--", "note.txt",
    ]);
    assert_eq!(out.status.code(), Some(1));
    let base = p.git(&["rev-parse", "HEAD"]);
    let json = String::from_utf8(out.stdout).unwrap();
    let expected = r#"{"base":"BASE","results":[{"name":"A","files":1,"added":1,"removed":1,"exit_code":1},{"name":"B","files":2,"added":1,"removed":1,"exit_code":0}]}"#;
    assert_eq!(json.trim(), expected.replace("BASE", base.trim()));
    let diff = ok(p.fon(&["diff", "A", "B"]));
    assert!(diff.contains("-alpha\n+bravo"), "{diff}");
    assert!(!diff.contains("-original"));
    assert!(ok(p.fon(&["diff", "B", "A"])).contains("-bravo\n+alpha"));
    assert!(
        ok(p.fon(&["compare", "A", "B", "--", "git", "status", "--short"]))
            .matches("PASS")
            .count()
            == 2
    );
    assert!(ok(p.fon(&["compare", "--json", "A", "B"])).contains(r#""exit_code":null"#));
    assert_eq!(
        fs::read_to_string(p.0.join("note.txt")).unwrap().trim(),
        "original"
    );
}

#[test]
fn list_and_path_locate_workspaces() {
    let p = Project::new("list");
    assert_eq!(ok(p.fon(&["list", "--json"])).trim(), "[]");
    ok(p.fon(&["new", "try-1"]));
    let json = ok(p.fon(&["list", "--json"]));
    let base = p.git(&["rev-parse", "HEAD"]);
    assert_eq!(
        json.trim(),
        r#"[{"name":"try-1","base":"BASE","path":".fon/tasks/try-1/work"}]"#
            .replace("BASE", base.trim())
    );
    let path = ok(p.fon(&["path", "try-1"]));
    assert_eq!(
        fs::canonicalize(path.trim()).unwrap(),
        p.work("try-1").canonicalize().unwrap()
    );
    assert!(!p.fon(&["path", "missing"]).status.success());
}

#[test]
fn compare_validates_all_names_before_running_checks() {
    let p = Project::new("check");
    ok(p.fon(&["new", "A"]));
    assert!(
        !p.fon(&["compare", "A", "missing", "--", "git", "rm", "note.txt"])
            .status
            .success()
    );
    assert!(p.work("A").join("note.txt").exists());
    assert!(!p.fon(&["compare", "A", "A", "--"]).status.success());
}

#[test]
fn rejects_mixed_bases_and_reserved_changes() {
    let p = Project::new("reserved-change");
    ok(p.fon(&["new", "A"]));
    fs::write(p.0.join("note.txt"), "later\n").unwrap();
    p.commit();
    ok(p.fon(&["new", "B"]));
    assert!(!p.fon(&["fork", "A", "C"]).status.success());
    assert!(!p.fon(&["diff", "A", "B"]).status.success());
    assert!(!p.fon(&["compare", "A", "B"]).status.success());
    let reserved = p.work("B").join(".FoN");
    fs::create_dir(&reserved).unwrap();
    fs::write(reserved.join("unexpected.txt"), "do not transfer").unwrap();
    assert!(!p.fon(&["apply", "B"]).status.success());
    assert!(!p.0.join(".fon/unexpected.txt").exists());
}

#[test]
fn preserves_staged_edits_and_takes_latest_content() {
    let p = Project::new("staged");
    ok(p.fon(&["new", "A"]));
    let path = p.work("A").join("note.txt");
    fs::write(&path, "staged\n").unwrap();
    ok(p.fon(&["run", "A", "--", "git", "add", "note.txt"]));
    fs::write(&path, "latest\n").unwrap();
    assert!(ok(p.fon(&["diff", "A"])).contains("+latest"));
    ok(p.fon(&["apply", "A"]));
    assert_eq!(
        fs::read_to_string(p.0.join("note.txt")).unwrap().trim(),
        "latest"
    );
    assert_eq!(
        ok(p.fon(&["run", "A", "--", "git", "show", ":note.txt"])).trim(),
        "staged"
    );
    assert!(p.git(&["diff", "--cached"]).is_empty());
}

#[test]
fn ignored_local_file_is_not_overwritten() {
    let p = Project::new("collision");
    let key = p.0.join("key.private");
    fs::write(&key, "original").unwrap();
    ok(p.fon(&["new", "A"]));
    fs::write(p.work("A").join(".gitignore"), "").unwrap();
    fs::write(p.work("A").join("key.private"), "replacement").unwrap();
    assert!(!p.fon(&["apply", "A", "--check"]).status.success());
    assert!(!p.fon(&["apply", "A"]).status.success());
    assert_eq!(fs::read_to_string(key).unwrap(), "original");
    assert_eq!(
        fs::read_to_string(p.0.join(".gitignore")).unwrap().trim(),
        "*.private"
    );
}

#[test]
fn demo_runs_real_checks_outside_the_callers_project() {
    let p = Project::new("demo");
    let demo = ok(p.fon(&["demo"]));
    assert!(demo.contains("FAIL (1)") && demo.contains("PASS"), "{demo}");
    assert!(demo.trim_end().ends_with("name=Fon\ndebug=false"));
    assert!(!p.0.join(".fon").exists());
    assert!(p.git(&["status", "--porcelain"]).is_empty());
}

#[test]
fn save_game_restores_exact_files_after_archive_and_new_commits() {
    let p = Project::new("saves");
    ok(p.fon(&["new", "A"]));
    let a = p.work("A");
    fs::write(a.join("note.txt"), "working\n").unwrap();
    ok(p.fon(&["run", "A", "--", "git", "add", "note.txt"]));
    fs::write(a.join("note.txt"), "latest\n").unwrap();
    fs::write(a.join("new.bin"), [0, 1, 0, 255]).unwrap();
    fs::write(a.join("token.private"), "ignored").unwrap();
    let first = ok(p.fon(&["save", "A", "登录完成 v1"]));
    assert!(first.contains("登录完成 v1"));
    fs::write(a.join("note.txt"), "oops\n").unwrap();
    assert!(!p.fon(&["load", "登录完成 v1", "A"]).status.success());
    assert_eq!(fs::read_to_string(a.join("note.txt")).unwrap(), "oops\n");
    assert_eq!(
        ok(p.fon(&["run", "A", "--", "git", "show", ":note.txt"])).trim(),
        "working"
    );
    ok(p.fon(&["discard", "A"]));
    fs::write(p.0.join("note.txt"), "next\n").unwrap();
    p.commit();
    fs::write(p.0.join("note.txt"), "not committed\n").unwrap();
    assert!(ok(p.fon(&["saves"])).contains("登录完成 v1"));
    ok(p.fon(&["load", "登录完成 v1", "B"]));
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
    assert!(!p.fon(&["apply", "B"]).status.success());
    assert_eq!(
        fs::read_to_string(p.0.join("note.txt")).unwrap(),
        "not committed\n"
    );
}

#[test]
fn repeated_save_titles_keep_both_versions_and_verify_integrity() {
    let p = Project::new("save-ids");
    ok(p.fon(&["new", "A"]));
    assert!(!p.fon(&["save", "A", "   "]).status.success());
    let s = ok(p.fon(&["save", "A", "start"]));
    let first = s.split_whitespace().next().unwrap();
    fs::remove_file(p.work("A").join("note.txt")).unwrap();
    let s = ok(p.fon(&["save", "A", "start"]));
    let second = s.split_whitespace().next().unwrap();
    assert_ne!(first, second);
    assert!(!p.fon(&["load", "start", "B"]).status.success());
    ok(p.fon(&["load", first, "B"]));
    assert!(p.work("B").join("note.txt").exists());
    ok(p.fon(&["load", second, "C"]));
    assert!(!p.work("C").join("note.txt").exists());
    fs::write(
        p.0.join(".fon/saves").join(second).join("changes.patch"),
        "",
    )
    .unwrap();
    assert!(!p.fon(&["load", second, "D"]).status.success());
    assert!(!p.work("D").exists());
    assert!(p.git(&["status", "--porcelain"]).is_empty());
}

#[test]
fn assistant_command_runs_inside_copy_and_can_recover_from_auto_save() {
    let p = Project::new("agent");
    ok(p.fon(&["new", "A"]));
    assert!(!p.fon(&["agent", "A", "./fake"]).status.success());
    assert!(!p.0.join(".fon/saves").exists());
    fs::write(p.work("A").join("note.txt"), "before agent\n").unwrap();
    ok(p.fon(&["agent", "A", "git", "--", "mv", "note.txt", "result.txt"]));
    assert!(p.work("A").join("result.txt").exists());
    assert!(p.0.join("note.txt").exists());
    let list = ok(p.fon(&["saves"]));
    let id = list.split_whitespace().next().unwrap();
    ok(p.fon(&["load", id, "B"]));
    assert_eq!(
        fs::read_to_string(p.work("B").join("note.txt"))
            .unwrap()
            .replace("\r\n", "\n"),
        "before agent\n"
    );
    assert!(!p.work("B").join("result.txt").exists());
    assert!(
        !p.fon(&["agent", "A", "git", "--", "unknown-command"])
            .status
            .success()
    );
    assert_eq!(ok(p.fon(&["saves"])).lines().count(), 2);
}

#[test]
fn sandbox_invalid_setting_or_unavailable_program_fails_closed() {
    let p = Project::new("sandbox-closed");
    ok(p.fon(&["new", "A"]));
    let out = p
        .command()
        .env("FON_SANDBOX", "typo")
        .args(["run", "A", "--", "git", "rm", "note.txt"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("FON_SANDBOX"));
    assert!(p.work("A").join("note.txt").exists());
    let out = p.fon(&["--sandbox", "run", "A", "--", "fon-missing-tool-123"]);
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
fn sandbox_rejects_invalid_limits_before_execution() {
    let p = Project::new("invalid-limit");
    ok(p.fon(&["new", "A"]));
    for value in ["", "0", "1.5", "-1", "86401", "overflow"] {
        let out = p.fon(&[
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
    ok(p.fon(&["new", "A"]));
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
    ok(p.fon(&["new", "A"]));
    ok(p.fon(&["new", "B"]));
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
    assert!(ok(p.fon(&["diff", "A"])).is_empty());
    assert_no_scratch(&p);
}

#[test]
#[ignore = "needs Windows AppContainer or Linux bubblewrap with user namespaces"]
fn sandbox_isolates_files_secrets_and_network_and_imports_only_the_patch() {
    let p = Project::new("sandbox-access");
    ok(p.fon(&["new", "A"]));
    ok(p.fon(&["new", "B"]));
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
    ok(p.fon(&["new", "A"]));
    ok(p.fon(&["new", "B"]));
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
    let saves = ok(p.fon(&["saves"]));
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
    assert!(ok(p.fon(&["diff", "A"])).is_empty());
    assert_no_scratch(&p);
}
