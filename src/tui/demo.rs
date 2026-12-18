use crate::{Result, Task, git};
use std::{fs, path::PathBuf};

// Keep the downloadable demo usable with only Git. This checks two literal
// source fragments, so the dashboard labels it separately from compiled tests.
pub const SOURCE_CHECK: &[&str] = &[
    "git",
    "grep",
    "--no-index",
    "--all-match",
    "-n",
    "-F",
    "-e",
    "let threshold = 5000;",
    "-e",
    "cents >= threshold",
    "--",
    "src/lib.rs",
];

pub fn command(root: &std::path::Path, policy: super::Policy) -> &'static [&'static str] {
    if matches!(policy, super::Policy::Sandbox(_)) {
        // Never probe a tool outside the sandbox on the user's behalf.
        return if cfg!(windows) {
            &[
                "powershell.exe",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "$s = [IO.File]::ReadAllText('src/lib.rs'); if ($s.Contains('let threshold = 5000;') -and $s.Contains('cents >= threshold')) { exit 0 } else { exit 1 }",
            ]
        } else {
            SOURCE_CHECK
        };
    }
    if git::in_dir("cargo", root)
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
    {
        &["cargo", "test", "--offline", "--lib", "--color", "never"]
    } else {
        SOURCE_CHECK
    }
}

// Both attempts start at the same revision. A fixes the price, B fixes the
// inclusive comparison too. Only the bundled example runs a command by default.
pub fn create() -> Result<PathBuf> {
    let root = crate::demo::create_temp_project("shipping")?;
    fs::create_dir(root.join("src"))?;
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"shipping\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n",
    )?;
    fs::write(root.join(".gitignore"), "/target/\n/Cargo.lock\n")?;
    let original = r#"pub fn free_shipping(cents: u32) -> bool {
    // Prices are in cents.
    let threshold = 6000;
    cents > threshold
}

// Cover all three sides of the boundary.
#[test]
fn below_limit() { assert!(!free_shipping(4999)); }
#[test]
fn at_limit() { assert!(free_shipping(5000)); }
#[test]
fn above_limit() { assert!(free_shipping(5001)); }
"#;
    let file = "src/lib.rs";
    fs::write(root.join(file), original)?;
    git::output(git::command(&root).args(["init", "-q"]))?;
    git::output(git::command(&root).args(["add", "."]))?;
    git::output(git::command(&root).args([
        "-c",
        "user.name=Fon Demo",
        "-c",
        "user.email=demo@example.invalid",
        "commit",
        "--no-gpg-sign",
        "-qm",
        "Shipping rules",
    ]))?;
    let a = Task::create(&root, "A", None)?;
    fs::write(a.work().join(file), original.replace("6000", "5000"))?;
    let b = Task::create(&root, "B", Some(&a))?;
    let path = b.work().join(file);
    fs::write(&path, fs::read_to_string(&path)?.replace(" > ", " >= "))?;
    Ok(root)
}
