//! `bash`: command lines, their output and how they end.

use super::*;

#[tokio::test]
async fn bash_runs_in_the_work_dir_merges_stderr_in_order_and_says_how_it_ended() {
    let fx = Fixture::new().await;
    fx.put("a.txt", "");
    assert_eq!(fx.bash("ls; exit 3", None).await, "a.txt\n[exit code 3]");
    assert_eq!(fx.bash("true", None).await, "[exit code 0]");
    assert_eq!(
        fx.bash("echo out; echo err >&2; echo again", None).await,
        "out\nerr\nagain\n[exit code 0]"
    );
    assert_eq!(
        fx.bash("printf partial", None).await,
        "partial\n[exit code 0]"
    );
}

#[tokio::test]
async fn bash_keeps_the_last_2000_lines_and_says_how_many_were_cut() {
    let fx = Fixture::new().await;
    let ran = fx.bash("seq 1 2500", None).await;
    let lines: Vec<&str> = ran.lines().collect();
    assert_eq!(lines.len(), 2002);
    assert_eq!(lines[0], "[500 earlier lines cut]");
    assert_eq!(lines[1], "501");
    assert_eq!(lines[2000], "2500");
    assert_eq!(lines[2001], "[exit code 0]");
    // Past 100 KB, the count still covers every cut line.
    let ran = fx.bash("seq 1 30000", None).await;
    let lines: Vec<&str> = ran.lines().collect();
    assert_eq!(lines[0], "[28000 earlier lines cut]");
    assert_eq!(lines[1], "28001");
}

#[tokio::test]
async fn bash_shows_the_end_of_a_last_line_longer_than_50_kb() {
    let fx = Fixture::new().await;
    let ran = fx
        .bash("head -c 60000 /dev/zero | tr '\\0' a; echo END", None)
        .await;
    let (note, rest) = ran.split_once('\n').unwrap();
    assert_eq!(note, "[showing the last 50 KB of a longer line]");
    assert!(rest.ends_with("aaaEND\n[exit code 0]"), "{rest:.80}");
    assert_eq!(rest.len(), 50 * 1024 + "[exit code 0]".len());
}

#[tokio::test]
async fn bash_stops_a_command_once_it_has_printed_10_mb() {
    let fx = Fixture::new().await;
    let ran = tokio::time::timeout(std::time::Duration::from_secs(30), fx.bash("yes", None))
        .await
        .expect("`yes` was not stopped");
    let lines: Vec<&str> = ran.lines().collect();
    assert!(lines[0].ends_with(" earlier lines cut]"), "{}", lines[0]);
    assert_eq!(lines.len(), 2002);
    assert!(lines[1..2001].iter().all(|line| *line == "y"));
    assert_eq!(lines[2001], "[stopped after printing 10 MB]");
}

#[tokio::test]
async fn bash_redacts_the_secrets_a_command_prints() {
    let fx = Fixture::new().await;
    let printed = "printf 'OPENAI_API_KEY=sk-test-probe-1234567890abcdef\\n\
        -----BEGIN RSA PRIVATE KEY-----\\nMIIEsecretbody\\n-----END RSA PRIVATE KEY-----\\n\
        after\\n'";
    assert_eq!(
        fx.bash(printed, None).await,
        "OPENAI_API_KEY=[REDACTED]\n[REDACTED]\nafter\n[exit code 0]"
    );
}

#[tokio::test]
async fn bash_drops_terminal_escape_sequences() {
    let fx = Fixture::new().await;
    assert_eq!(
        fx.bash(
            "printf '\\033[31mred\\033[0m and \\033]8;;http://x\\007link\\033]8;;\\007\\n'",
            None
        )
        .await,
        "red and link\n[exit code 0]"
    );
    // A title ended by `ESC \`, and a charset choice: `ESC (`, then one final character.
    assert_eq!(
        fx.bash("printf '\\033]0;title\\033\\\\after \\033(Bplain\\n'", None)
            .await,
        "after plain\n[exit code 0]"
    );
}

#[tokio::test]
async fn bash_past_its_timeout_is_stopped() {
    let fx = Fixture::new().await;
    assert_eq!(
        fx.bash("echo started; sleep 5", Some(1)).await,
        "started\n[timed out after 1s and was stopped]"
    );
    assert_eq!(
        fx.bash("sleep 1", None).await,
        "[exit code 0]",
        "no `timeout` waits until the command ends"
    );
}

#[tokio::test]
async fn bash_with_a_zero_timeout_fails_and_runs_nothing() {
    let fx = Fixture::new().await;
    assert_eq!(
        fx.bash("touch ran", Some(0)).await,
        "Err: `timeout` must be at least 1; leave it out to wait until the command ends"
    );
    assert!(!fx.exists("ran"));
}

#[tokio::test]
async fn bash_that_prints_nothing_before_its_timeout_says_why_it_may_be_silent() {
    let fx = Fixture::new().await;
    assert_eq!(
        fx.bash("sleep 5", Some(1)).await,
        format!("[timed out after 1s and was stopped{SILENT}]")
    );
}

/// What a timed-out `bash` adds when the command printed nothing.
const SILENT: &str = ". It printed nothing. If it should have, it may hold its output back when \
                      that is not a terminal (`python3 -u` or `stdbuf -oL` make it print as it \
                      goes); if it needs longer, give a larger `timeout`";

#[tokio::test]
async fn bash_names_the_signal_that_ended_a_command_and_what_likely_sent_it() {
    let fx = Fixture::new().await;
    for (signal, ended) in [
        (
            "TERM",
            "[ended by SIGTERM (signal 15): something on this machine asked it to stop]",
        ),
        (
            "KILL",
            "[ended by SIGKILL (signal 9): something on this machine killed it, \
             such as the out-of-memory killer or a `kill`]",
        ),
    ] {
        assert_eq!(
            fx.bash(&format!("echo before; kill -{signal} $$"), None)
                .await,
            format!("before\n{ended}")
        );
    }
}

#[test]
fn bash_names_a_shell_that_is_not_bash() {
    let description = |shell: &str| {
        crate::builtin::bash::tool(Some(&SandboxPath::new(shell).unwrap())).description
    };
    let (bash, sh) = (description("/bin/bash"), description("/bin/sh"));
    assert!(!bash.contains("not bash"), "{bash}");
    assert!(
        sh.contains("The shell is `/bin/sh`, not bash: write POSIX sh"),
        "{sh}"
    );
}
