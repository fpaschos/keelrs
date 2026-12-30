//! Commands in the local sandbox, through the public API, on a temp dir:
//! where they start, their output, environment, timeouts and process group.

#![allow(clippy::disallowed_methods)] // the test sets up its dir on the host

use std::time::Duration;

use futures::{Stream, StreamExt};
use keelrs::sandbox::{self, Chunk, ExecRequest, Execution, Exit};

use crate::support::{open, temp_dir};

/// Whether process `pid` ends within 5 s, checked from inside `sb`.
async fn gone(sb: &keelrs::sandbox::Sandbox, pid: &str) -> bool {
    let alive = format!("kill -0 {} 2>/dev/null && echo alive", pid.trim());
    for _ in 0..50 {
        let ran = sb.exec(ExecRequest::shell(&alive)).await.unwrap().run();
        if ran.await.unwrap().stdout.is_empty() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

/// Whether process `pid` ends within 5 s, checked on the host: for a test
/// whose runtime is gone.
#[allow(clippy::disallowed_types)]
fn gone_from_host(pid: &str) -> bool {
    for _ in 0..50 {
        let alive = std::process::Command::new("kill")
            .args(["-0", pid])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
        if !alive.success() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

#[tokio::test]
async fn a_command_starts_in_the_work_dir_and_reports_its_exit() {
    let dir = temp_dir();
    std::fs::create_dir_all(dir.join("inner")).unwrap();
    let sb = open(&dir).await.work_dir("inner");
    let ran = sb
        .exec(ExecRequest::shell("pwd; echo oops >&2; exit 3"))
        .await
        .unwrap()
        .run()
        .await
        .unwrap();
    assert_eq!(ran.stdout, format!("{}\n", dir.join("inner").display()));
    assert_eq!(ran.stderr, "oops\n");
    assert_eq!(ran.exit, Exit::Code(3));
}

#[tokio::test]
async fn merge_stderr_keeps_both_streams_in_order_on_stdout() {
    let dir = temp_dir();
    let sb = open(&dir).await;
    let ran = sb
        .exec(ExecRequest::shell("echo one; echo two >&2; echo three").merge_stderr())
        .await
        .unwrap()
        .run()
        .await
        .unwrap();
    assert_eq!(ran.stdout, "one\ntwo\nthree\n");
    assert_eq!(ran.stderr, "");
}

#[tokio::test]
async fn a_command_sees_the_allowlist_with_the_builder_changes_but_not_the_host() {
    // Cargo sets `CARGO_PKG_NAME` for this test process.
    assert!(std::env::var("CARGO_PKG_NAME").is_ok());
    let dir = temp_dir();
    let sb = sandbox::local()
        .root(dir.path())
        .env("KEELRS_GIVEN", "yes")
        .env_remove("HOME")
        .open()
        .await
        .unwrap();
    let ran = sb
        .exec(ExecRequest::shell(
            "echo \"$CARGO_PKG_NAME|$KEELRS_GIVEN|${PATH:+path}|${HOME-unset}\"",
        ))
        .await
        .unwrap()
        .run()
        .await
        .unwrap();
    assert_eq!(ran.stdout, "|yes|path|unset\n");
    // Without the builder changes, `HOME` passes the allowlist.
    let home = std::env::var("HOME").unwrap();
    let ran = open(&dir)
        .await
        .exec(ExecRequest::shell("echo \"$HOME\""))
        .await
        .unwrap()
        .run()
        .await
        .unwrap();
    assert_eq!(ran.stdout, format!("{home}\n"));
}

#[tokio::test]
async fn a_killed_command_ends_killed() {
    let dir = temp_dir();
    let sb = open(&dir).await;
    let started = std::time::Instant::now();
    let mut running = sb.exec(ExecRequest::shell("sleep 30")).await.unwrap();
    running.kill();
    assert_eq!(running.wait().await.unwrap(), Exit::Killed);
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[tokio::test]
async fn git_terminal_prompt_defaults_off_and_the_builder_overrides_it() {
    let dir = temp_dir();
    let line = || ExecRequest::shell("echo $GIT_TERMINAL_PROMPT");
    let ran = open(&dir).await.exec(line()).await.unwrap().run().await;
    assert_eq!(ran.unwrap().stdout, "0\n");

    let sb = sandbox::local()
        .root(dir.path())
        .env("GIT_TERMINAL_PROMPT", "1")
        .open()
        .await
        .unwrap();
    let ran = sb.exec(line()).await.unwrap().run().await;
    assert_eq!(ran.unwrap().stdout, "1\n");
}

#[tokio::test]
async fn git_commit_without_a_message_fails_at_once_for_want_of_an_editor() {
    let dir = temp_dir();
    let sb = open(&dir).await;
    let commit = "git init -q . && git -c user.name=t -c user.email=t@t commit -q --allow-empty";
    let request = ExecRequest::shell(commit).timeout(Duration::from_secs(10));
    let ran = sb.exec(request).await.unwrap().run().await.unwrap();
    assert!(matches!(ran.exit, Exit::Code(code) if code != 0), "{ran:?}");
    assert!(ran.stderr.contains("no editor here"), "{ran:?}");
}

#[tokio::test]
async fn the_builder_overrides_a_non_interactive_default() {
    let dir = temp_dir();
    let line = || ExecRequest::shell("echo $EDITOR $PAGER");
    let sb = sandbox::local()
        .root(dir.path())
        .env("EDITOR", "nano")
        .open()
        .await
        .unwrap();
    let ran = sb.exec(line()).await.unwrap().run().await;
    assert_eq!(ran.unwrap().stdout, "nano cat\n");
}

#[tokio::test]
async fn a_shell_line_runs_in_the_shell_resolved_at_open_whatever_the_path() {
    let dir = temp_dir();
    let sb = open(&dir).await;
    let shell = sb.shell().unwrap().to_string();
    assert!(
        shell.ends_with("/bash") || shell.ends_with("/sh"),
        "{shell}"
    );
    let ran = sb
        .exec(ExecRequest::shell("echo $0").env("PATH", "/nowhere"))
        .await
        .unwrap()
        .run()
        .await
        .unwrap();
    assert_eq!(ran.stdout, format!("{shell}\n"));
}

#[tokio::test]
async fn dropping_an_execution_kills_its_group() {
    let dir = temp_dir();
    let sb = open(&dir).await;
    let mut running = sb
        .exec(ExecRequest::shell("sleep 30 & echo $!; wait"))
        .await
        .unwrap();
    let Some(Chunk::Out(pid)) = running.next().await else {
        panic!("no pid");
    };
    drop(running);
    assert!(
        gone(&sb, &pid).await,
        "the background sleep outlived its dropped execution"
    );
}

#[test]
fn a_command_does_not_outlive_its_runtime() {
    let dir = temp_dir();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let (pid, running) = runtime.block_on(async {
        let sb = open(&dir).await;
        let mut running = sb
            .exec(ExecRequest::shell("sleep 30 & echo $!; wait"))
            .await
            .unwrap();
        let Some(Chunk::Out(pid)) = running.next().await else {
            panic!("no pid");
        };
        (pid.trim().to_owned(), running)
    });
    // The execution outlives the runtime, so only the runtime's end can stop it.
    drop(runtime);
    drop(running);
    assert!(
        gone_from_host(&pid),
        "the background sleep outlived its runtime"
    );
}

#[test]
fn a_command_does_not_outlive_a_runtime_that_ends_as_it_starts() {
    let dir = temp_dir();
    // On one thread, nothing polls the command's task before the runtime ends.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let pid = dir.join("pid");
    let running = runtime.block_on(async {
        let sb = open(&dir).await;
        let running = sb
            .exec(ExecRequest::shell(format!(
                "echo $$ > {}; sleep 30; true",
                pid.display()
            )))
            .await
            .unwrap();
        // Blocks the thread on purpose, until the command runs.
        while std::fs::read_to_string(&pid).unwrap_or_default().is_empty() {
            std::thread::sleep(Duration::from_millis(10));
        }
        running
    });
    drop(runtime);
    drop(running);
    let pid = std::fs::read_to_string(pid).unwrap();
    assert!(
        gone_from_host(pid.trim()),
        "the command outlived its runtime"
    );
}

#[tokio::test]
async fn a_background_leftover_does_not_hold_the_command_open() {
    let dir = temp_dir();
    let sb = open(&dir).await;
    let started = std::time::Instant::now();
    let ran = sb
        .exec(ExecRequest::shell("sleep 100 & echo hi"))
        .await
        .unwrap()
        .run()
        .await
        .unwrap();
    assert_eq!(ran.stdout, "hi\n");
    assert_eq!(ran.exit, Exit::Code(0));
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn wait_discards_unread_output_instead_of_blocking_the_command() {
    let dir = temp_dir();
    let sb = open(&dir).await;
    let running = sb
        .exec(ExecRequest::shell("head -c 100000000 /dev/zero"))
        .await
        .unwrap();
    let exit = tokio::time::timeout(Duration::from_secs(30), running.wait()).await;
    assert_eq!(exit.expect("wait hung").unwrap(), Exit::Code(0));
}

#[tokio::test]
async fn a_process_that_leaves_the_group_does_not_hold_the_command_open() {
    let dir = temp_dir();
    let sb = open(&dir).await;
    let started = std::time::Instant::now();
    let ran = sb
        .exec(ExecRequest::shell(
            "perl -MPOSIX -e 'POSIX::setsid(); sleep 30' & echo hi",
        ))
        .await
        .unwrap()
        .run();
    let ran = tokio::time::timeout(Duration::from_secs(10), ran).await;
    assert_eq!(ran.expect("run hung").unwrap().stdout, "hi\n");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn a_timeout_stops_a_group_member_that_ignores_sigterm() {
    let dir = temp_dir();
    let sb = open(&dir).await;
    let pid = dir.join("pid");
    let line = format!(
        "(trap '' TERM; sleep 30) >/dev/null 2>&1 & echo $! > {}; sleep 30",
        pid.display()
    );
    let ran = sb
        .exec(ExecRequest::shell(line).timeout(Duration::from_millis(300)))
        .await
        .unwrap()
        .run()
        .await
        .unwrap();
    assert_eq!(ran.exit, Exit::TimedOut);
    let pid = std::fs::read_to_string(pid).unwrap();
    assert!(
        gone(&sb, &pid).await,
        "a member that ignored SIGTERM outlived the timeout"
    );
}

#[tokio::test]
async fn a_long_line_is_split_between_characters_and_a_bad_byte_shows_as_u_fffd() {
    let dir = temp_dir();
    let sb = open(&dir).await;
    for (line, stdout) in [
        (
            "perl -CO -e 'print \"a\", \"\\x{e9}\" x 100000'",
            format!("a{}", "\u{e9}".repeat(100_000)),
        ),
        // An invalid byte inside a line.
        ("printf 'a\\377b\\n'", "a\u{fffd}b\n".to_owned()),
        // Output that ends inside a character.
        ("printf 'a\\342\\202'", "a\u{fffd}".to_owned()),
    ] {
        let ran = sb
            .exec(ExecRequest::shell(line))
            .await
            .unwrap()
            .run()
            .await
            .unwrap();
        assert_eq!(ran.stdout, stdout, "{line}");
    }
}

#[tokio::test]
async fn run_keeps_the_last_64_mib_of_a_larger_output_without_slowing_down() {
    let dir = temp_dir();
    let sb = open(&dir).await;
    let run = sb
        .exec(ExecRequest::shell("yes | head -c 80000000"))
        .await
        .unwrap()
        .run();
    let ran = tokio::time::timeout(Duration::from_secs(30), run)
        .await
        .expect("80 MB of output took over 30s")
        .unwrap();
    assert_eq!(ran.stdout.len(), 64 * 1024 * 1024);
    assert!(ran.stdout == "y\n".repeat(32 * 1024 * 1024));
}

#[test]
fn an_execution_is_a_send_unpin_stream_of_chunks() {
    fn check<S: Stream<Item = Chunk> + Send + Unpin + 'static>() {}
    check::<Execution>();
}
