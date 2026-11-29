//! `edit`: exact and evened-out replacements, stale files, and its refusals.

use super::*;

/// Lines `l1` to `l{last}`, one per line.
fn numbered(last: usize) -> String {
    (1..=last).map(|n| format!("l{n}\n")).collect()
}

/// `new {n}` for each `n`, one per line, without the last newline.
fn new_lines(range: std::ops::Range<usize>) -> String {
    range
        .map(|n| format!("new {n}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `l{n}` for each `n`, one per line, without the last newline.
fn old_lines(range: std::ops::RangeInclusive<usize>) -> String {
    range
        .map(|n| format!("l{n}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[tokio::test]
async fn edit_replaces_exact_text_and_shows_the_lines_around_it() {
    let n20 = numbered(20);
    // (path, file, edits, reply)
    let rows: [(&str, &str, &[(&str, &str)], &str); 10] = [
        (
            "src/lib.rs",
            LIB,
            &[("    x * 2", "    x + x")],
            "Edited src/lib.rs: line 6.\n[lines 3-9]\n}\n\npub fn twice(x: i32) -> i32 {\n    x + x\n}\n\npub fn thrice(x: i32) -> i32 {",
        ),
        (
            "n.txt",
            &n20,
            &[("\nl6\n", "\nl6a\nl6b\n")],
            "Edited n.txt: lines 6-7 (+1 line).\n[lines 3-10]\nl3\nl4\nl5\nl6a\nl6b\nl7\nl8\nl9",
        ),
        (
            "n.txt",
            &n20,
            &[("\nl6\n", "\nl6a\nl6b\nl6c\n")],
            "Edited n.txt: lines 6-8 (+2 lines).\n[lines 3-11]\nl3\nl4\nl5\nl6a\nl6b\nl6c\nl7\nl8\nl9",
        ),
        (
            "n.txt",
            &n20,
            &[("\nl6\n", "\n")],
            "Edited n.txt: line 6 (-1 line).\n[lines 3-8]\nl3\nl4\nl5\nl7\nl8\nl9",
        ),
        (
            "n.txt",
            &n20,
            &[("\nl20\n", "\n")],
            "Edited n.txt: line 19 (-1 line).\n[lines 16-19]\nl16\nl17\nl18\nl19",
        ),
        (
            "n.txt",
            &n20,
            &[("\nl6\n", "\nsix\n"), ("\nl9\n", "\nnine\n")],
            "Edited n.txt: lines 6, 9.\n[lines 3-12]\nl3\nl4\nl5\nsix\nl7\nl8\nnine\nl10\nl11\nl12",
        ),
        (
            "n.txt",
            &n20,
            &[("\nl6\n", "\nsix\n"), ("\nl13\n", "\nthirteen\n")],
            "Edited n.txt: lines 6, 13.\n[lines 3-16]\nl3\nl4\nl5\nsix\nl7\nl8\nl9\nl10\nl11\nl12\nthirteen\nl14\nl15\nl16",
        ),
        (
            "n.txt",
            &n20,
            &[("\nl3\n", "\nthree\n"), ("\nl17\n", "\nseventeen\n")],
            "Edited n.txt: lines 3, 17.\n[lines 1-6]\nl1\nl2\nthree\nl4\nl5\nl6\n[lines 14-20]\nl14\nl15\nl16\nseventeen\nl18\nl19\nl20",
        ),
        (
            "n.txt",
            &n20,
            &[("\nl3\n", "\n"), ("\nl12\n", "\ntwelve\n")],
            "Edited n.txt: line 3, 11 (-1 line).\n[lines 1-5]\nl1\nl2\nl4\nl5\nl6\n[lines 8-14]\nl9\nl10\nl11\ntwelve\nl13\nl14\nl15",
        ),
        (
            "n.txt",
            "only\n",
            &[("only\n", "")],
            "Edited n.txt: line 1 (-1 line).",
        ),
    ];
    for (path, file, edits, reply) in rows {
        let fx = Fixture::new().await;
        fx.put(path, file);
        fx.read(path, None, None).await;
        let sent: Vec<_> = edits.iter().map(|&(old, new)| (old, new, false)).collect();
        assert_eq!(fx.edit(path, &sent).await, reply, "{edits:?}");
        let after = edits.iter().fold(file.to_owned(), |text, (old, new)| {
            text.replacen(old, new, 1)
        });
        assert_eq!(fx.get(path), after, "{edits:?}");
    }
}

#[tokio::test]
async fn edit_of_a_long_run_shows_its_ends_and_counts_the_middle() {
    let n100 = numbered(100);
    let new = |count| format!("\n{}\n", new_lines(0..count));
    // (old_text, new_text, reply)
    let rows = [
        // 43 lines from line 1: 15, 13 left out, 15.
        (
            "l1\n".to_owned(),
            format!("{}\n", new_lines(0..40)),
            format!(
                "Edited n.txt: lines 1-40 (+39 lines).\n[lines 1-43]\n{}\n[… 13 lines]\n{}\nl2\nl3\nl4",
                new_lines(0..15),
                new_lines(28..40),
            ),
        ),
        // 46 lines from line 47: 15, 16 left out, 15.
        (
            "\nl50\n".to_owned(),
            new(40),
            format!(
                "Edited n.txt: lines 50-89 (+39 lines).\n[lines 47-92]\nl47\nl48\nl49\n{}\n[… 16 lines]\n{}\nl51\nl52\nl53",
                new_lines(0..12),
                new_lines(28..40),
            ),
        ),
        // 31 lines, the fewest that are cut: 15, 1 left out, 15.
        (
            "\nl50\n".to_owned(),
            new(25),
            format!(
                "Edited n.txt: lines 50-74 (+24 lines).\n[lines 47-77]\nl47\nl48\nl49\n{}\n[… 1 lines]\n{}\nl51\nl52\nl53",
                new_lines(0..12),
                new_lines(13..25),
            ),
        ),
        // 30 lines are shown whole.
        (
            "\nl50\n".to_owned(),
            new(24),
            format!(
                "Edited n.txt: lines 50-73 (+23 lines).\n[lines 47-76]\nl47\nl48\nl49\n{}\nl51\nl52\nl53",
                new_lines(0..24),
            ),
        ),
    ];
    for (old, new, reply) in rows {
        let fx = Fixture::new().await;
        fx.put("n.txt", &n100);
        fx.read("n.txt", None, None).await;
        assert_eq!(fx.edit("n.txt", &[(&old, &new, false)]).await, reply);
    }
}

#[tokio::test]
async fn edit_of_many_places_lists_8_and_shows_up_to_60_lines() {
    let fx = Fixture::new().await;
    fx.put("n.txt", &numbered(100));
    fx.read("n.txt", None, None).await;
    // Ten places, l5 to l95; seven lines shown around each.
    let olds: Vec<String> = (0..10).map(|i| format!("\nl{}\n", 10 * i + 5)).collect();
    let news: Vec<String> = (0..10).map(|i| format!("\nL{}\n", 10 * i + 5)).collect();
    let edits: Vec<_> = olds
        .iter()
        .zip(&news)
        .map(|(old, new)| (old.as_str(), new.as_str(), false))
        .collect();
    // Nine places make 63 lines, past 60, so the tenth is not shown.
    let shown: String = (0..9)
        .map(|i| {
            let at = 10 * i + 5;
            format!(
                "\n[lines {}-{}]\n{}\nL{at}\n{}",
                at - 3,
                at + 3,
                old_lines(at - 3..=at - 1),
                old_lines(at + 1..=at + 3),
            )
        })
        .collect();
    assert_eq!(
        fx.edit("n.txt", &edits).await,
        format!(
            "Edited n.txt: lines 5, 15, 25, 35, 45, 55, 65, 75, and 2 more.{shown}\n\
             [1 more changed places not shown; read them to see them]"
        )
    );
}

#[tokio::test]
async fn edit_of_text_found_nowhere_shows_the_closest_text() {
    let fx = Fixture::new().await;
    fx.put(
        "main.rs",
        "fn main() {\n    let total = add(1, 2);\n    println!(\"{total}\");\n}\n",
    );
    fx.read("main.rs", None, None).await;
    let missed = fx
        .edit(
            "main.rs",
            &[(
                "    let total = add(1, 3);\n",
                "    let total = add(2, 3);\n",
                false,
            )],
        )
        .await;
    assert!(
        missed.contains("copy it from the closest text in the file, shown below")
            && missed.contains("is line 2:\n    let total = add(1, 2);")
            && !missed.contains("read it again"),
        "{missed}"
    );
}

#[tokio::test]
async fn edit_of_a_file_changed_elsewhere_since_it_was_read_keeps_that_change() {
    let fx = Fixture::new().await;
    fx.put("src/lib.rs", LIB);
    fx.read("src/lib.rs", None, None).await;
    fx.put("src/lib.rs", &format!("{LIB}// someone else\n"));
    assert_eq!(
        fx.edit("src/lib.rs", &[("    x * 3", "    x + x + x", false)])
            .await,
        "Edited src/lib.rs: line 10.\n[lines 7-12]\n}\n\npub fn thrice(x: i32) -> i32 {\n    x + x + x\n}\n// someone else"
    );
    assert_eq!(
        fx.get("src/lib.rs"),
        format!("{}// someone else\n", LIB.replace("x * 3", "x + x + x"))
    );
}

#[tokio::test]
async fn edit_of_text_changed_since_it_was_read_asks_for_a_new_read() {
    let fx = Fixture::new().await;
    fx.put("src/lib.rs", LIB);
    fx.read("src/lib.rs", None, None).await;
    fx.put("src/lib.rs", &LIB.replace("x * 3", "3 * x"));
    assert_eq!(
        fx.edit("src/lib.rs", &[("    x * 3", "    x + x + x", false)])
            .await,
        "Err: `old_text` was not found, not even ignoring trailing whitespace: `src/lib.rs` changed since it was last read, so read it again and copy `old_text` from what it holds now. `src/lib.rs` was not changed; fix the edit and send it again."
    );
    // A file never read is not taken as changed by the read of another.
    fx.put("b.txt", "b\n");
    let missed = fx.edit("b.txt", &[("absent", "x", false)]).await;
    assert!(
        missed.starts_with("Err: `old_text` was not found")
            && !missed.contains("since it was last read"),
        "{missed}"
    );
}

#[tokio::test]
async fn edit_of_a_file_grown_past_16_mb_since_it_was_read_is_refused_and_leaves_it_whole() {
    let fx = Fixture::new().await;
    fx.put("big.txt", "keep\n");
    fx.read("big.txt", None, None).await;
    let grown = format!("keep\n{}", "x\n".repeat(9 * 1024 * 1024));
    fx.put("big.txt", &grown);
    assert_eq!(
        fx.edit("big.txt", &[("keep", "kept", false)]).await,
        "Err: big.txt is larger than 16 MB"
    );
    assert_eq!(fx.get("big.txt").len(), grown.len());
}
