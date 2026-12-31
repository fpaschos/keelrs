# /// script
# requires-python = ">=3.15"
# dependencies = []
# ///
"""A keelrs investigator and a Claude Code builder in one agent-workspace crew.
scripts/verify.sh crew runs it.

usage: verify-crew.py <keelrsd> <evidence folder>

It needs what the user of a crew has: Emacs with agent-workspace, agent-shell and
their packages (one folder each in EMACS_PACKAGES, by default Doom's), `bd`, and a
Claude Code that is logged in. agent-workspace does not read `effort:` in a role
itself, so it also needs a `crew.el` that does: CREW_EL, by default the one of the
crew's project that runs this script. The crew runs in an Emacs of its own, with its own
TMPDIR (so its own server) and a throwaway repository, on the lines of
keelrsd/README.md. The evidence folder gets the issue at each change, the text of
each agent's session, and the logs. Prints each check as a line of JSON.
"""

import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from processes import CREW, kill_left, running, until

KEELRSD, OUT = sys.argv[1], Path(sys.argv[2])
README = (Path(__file__).parent.parent / "keelrsd/README.md").read_text()
MODEL = "anthropic/claude-haiku-4-5"  # of the second agent; the first has the daemon's own
BUG = '#!/bin/sh\n# Prints the sum of its two numbers.\necho $(($1 - $2))\n'


def packages():
    given = os.environ.get("EMACS_PACKAGES")
    builds = [Path(given)] if given else sorted(Path.home().glob(".config/emacs/.local/straight/build-*"))
    found = [build for build in builds if (build / "agent-workspace").is_dir()]
    if not found:
        sys.exit("no agent-workspace: set EMACS_PACKAGES to the folder of the Emacs packages")
    return found[-1]


def crew_el():
    project = os.environ.get("AGENT_WORKSPACE_PROJECT")
    given = os.environ.get("CREW_EL") or (project and f"{project}/.agent-workspace/crew.el")
    if not given or not Path(given).is_file():
        sys.exit("no crew.el: set CREW_EL to a file that makes agent-workspace read `effort:` in a role")
    return Path(given).read_text()


PACKAGES = packages()
CREW_EL = crew_el()
COMMAND = PACKAGES / "agent-workspace/bin/agent-workspace"
# Not in TMPDIR: a socket's path has at most 103 bytes on macOS.
ROOT = Path(tempfile.mkdtemp(prefix="crew-", dir="/tmp")).resolve()
REPO = ROOT / "demo"
STARTED = time.monotonic()
processes = []


def check(name, ok, detail=""):
    print(json.dumps({"name": name, "ok": bool(ok), "detail": str(detail)[:400]}), flush=True)


def env(**changes):
    dropped = (*CREW, "ANTHROPIC_API_KEY", "CLAUDECODE", "EMACS_SOCKET_NAME")
    kept = {k: v for k, v in os.environ.items() if k not in dropped and not k.startswith("CLAUDE_CODE")}
    return {**kept, "TMPDIR": str(ROOT / "tmp"), **changes}


def run(*command):
    done = subprocess.run(command, cwd=REPO, env=env(), capture_output=True, text=True, timeout=60)
    if done.returncode:
        raise RuntimeError(f"{command}: {done.stdout} {done.stderr}")
    return done.stdout


def start(name, command, **changes):
    log = OUT / f"{name}.log"
    with log.open("w") as out:
        process = subprocess.Popen(
            command, cwd=ROOT, env=env(**changes), stdin=subprocess.DEVNULL, stdout=out, stderr=out, start_new_session=True
        )
    processes.append(process)
    return process, log


def lisp(form):
    return run("emacsclient", "--timeout=20", "--eval", form).strip()


def crew(*arguments):
    return json.loads(run(str(COMMAND), *arguments, "--project", str(REPO)))


def agents():
    return {agent["name"]: agent for agent in crew("status")["agents"]}


def issue(id):
    return json.loads(run("bd", "show", id, "--json"))[0]


def session(name):
    """The text of the agent's session, also kept as evidence."""
    form = f'''(let ((buffer (agent-workspace-agent-buffer (agent-workspace-agent "{name}" "{REPO}/"))))
      (when (buffer-live-p buffer)
        (with-current-buffer buffer
          (write-region (point-min) (point-max) "{OUT}/{name}.txt" nil 'quiet))))'''
    lisp(form)
    file = OUT / f"{name}.txt"
    return file.read_text() if file.exists() else ""


def lines_of(language, holding):
    """The README's code block of `language` that has `holding`."""
    blocks = re.findall(rf"^( *)```{language}\n(.*?)^ *```", README, re.M | re.S)
    return next(body for _, body in blocks if holding in body)


def role(shipped, lines, name=None):
    """The project's copy of a role that agent-workspace ships, with `lines` in its front matter."""
    name = name or shipped
    text = (PACKAGES / f"agent-workspace/starters/roles/{shipped}.md").read_text()
    folder = REPO / ".agent-workspace/roles"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / f"{name}.md").write_text(text.replace(f"name: {shipped}\n", f"name: {name}\n{lines}", 1))


def prepare():
    for folder in ("tmp", "home", "demo"):
        (ROOT / folder).mkdir()
    # The daemon has a HOME of its own, so its pipes need it too.
    pipe = ROOT / "keelrsd"
    pipe.write_text(f'#!/bin/sh\nHOME={ROOT}/home exec {KEELRSD} "$@"\n')
    pipe.chmod(0o755)
    (REPO / "add.sh").write_text(BUG)
    kind = lines_of("yaml", "kind:").strip() + "\n"
    role("investigator", f"{kind}effort: high\n")
    # Beside the roles: it applies only to a project that has it.
    (REPO / ".agent-workspace/crew.el").write_text(CREW_EL)
    role("investigator", f"{kind}model: {MODEL}\n", name="sleuth")
    role("builder", "model: haiku\n")
    run("git", "init", "-q", "-b", "main")
    run("git", "config", "user.name", "Demo")
    run("git", "config", "user.email", "demo@example.com")
    run("bd", "init", "--non-interactive", "--prefix", "demo", "--skip-agents", "--skip-hooks")
    run("git", "add", "-A")
    run("git", "commit", "-qm", "Start")
    config = lines_of("elisp", "defun my/keelrs-config").replace("/path/to/keelrsd", str(pipe))
    (ROOT / "init.el").write_text(f''';;; -*- lexical-binding: t -*-
(dolist (folder (directory-files "{PACKAGES}" t "\\\\`[^.]"))
  (when (file-directory-p folder) (add-to-list 'load-path folder)))
(require 'agent-shell)
(require 'agent-workspace)
{config}
{lines_of("elisp", "agent-workspace-kinds")}
(agent-workspace-mode 1)
(require 'agent-workspace-parts)
(load "{REPO}/.agent-workspace/crew.el")
''')


def main():
    prepare()
    key = os.environ["ANTHROPIC_API_KEY"]
    daemon, log = start("serve", [KEELRSD, "serve"], HOME=str(ROOT / "home"), ANTHROPIC_API_KEY=key)
    until(lambda: "listening" in log.read_text(), 10)
    _, emacs_log = start("emacs", ["emacs", "-Q", "--fg-daemon=server", "-l", str(ROOT / "init.el")])
    # The log says that Emacs starts before its server listens.
    if not until((ROOT / f"tmp/emacs{os.getuid()}/server").exists, 30):
        raise RuntimeError(f"Emacs did not start: {emacs_log.read_text()[-300:]}")

    # Two keelrs agents, and the builder; none has work yet.
    crew("new", "--role", "investigator", "--name", "iris")
    crew("new", "--role", "sleuth", "--name", "otto", "--prompt",
         "Run exactly this in bash, and reply with its output: echo actor=$BEADS_ACTOR agent=$AGENT_WORKSPACE_AGENT")
    crew("new", "--role", "builder", "--name", "bob")
    until(lambda: all(a["state"] not in ("waking", "stuck") for a in agents().values()), 30, every=0.5)
    now = agents()
    (OUT / "status.json").write_text(json.dumps(now, indent=1))
    check("1 the investigator starts with no error", now["iris"]["state"] == "desk", now["iris"])

    level = lisp(f'''(with-current-buffer (agent-workspace-agent-buffer (agent-workspace-agent "iris" "{REPO}/"))
      (agent-shell-config-option-value :category "thought_level"))''')
    check("7 iris's session is at the effort of her role", level == '"high"', level)
    iris = session("iris")
    warned = [line for line in (iris + emacs_log.read_text()).splitlines() if re.search(r"effort|thought_level|config option", line)]
    warned = [line for line in warned if re.search(r"warning|unknown|ignored|skipped|failed|not offer", line, re.I)]
    check("7 and Emacs shows no warning about it", "thought_level: requesting high" in iris and not warned, warned or iris[:400])

    id = json.loads(run(
        "bd", "create", "--json", "--title", "add.sh 2 3 prints -1", "--type", "bug", "--labels", "investigation",
        "--description", "`sh add.sh 2 3` must print 5. Find the cause. The investigator also runs "
        "`echo actor=$BEADS_ACTOR` in bash, and writes its exact output in the notes.",
    ))["id"]
    crew("give", id, "--to", "iris")
    history = []

    def follow(done, seconds):
        """Keeps each change of the issue until `done(issue)`; the issue then."""
        def look():
            seen = issue(id)
            told = {k: seen.get(k) for k in ("status", "assignee", "labels", "notes", "design")}
            if not history or history[-1]["issue"] != told:
                history.append({"seconds": round(time.monotonic() - STARTED), "issue": told})
                (OUT / "issue.json").write_text(json.dumps(history, indent=1))
            return done(seen) and seen
        return until(look, seconds, every=0.5) or issue(id)

    taken = follow(lambda i: i.get("assignee") == "iris" and i["status"] == "in_progress", 30)
    check("2 the issue names the investigator as its assignee", taken.get("assignee") == "iris", taken.get("assignee"))
    handed = follow(lambda i: "build" in i.get("labels", []) and i["status"] == "open", 180)
    found = f"{handed.get('notes', '')}\n{handed.get('design', '')}"
    session("iris")
    check("3 the issue has the cause", "add.sh" in found and re.search(r"subtract|minus|`-`|\$1 - \$2", found), found)
    check("4 the investigator hands the issue to the builders", "build" in handed.get("labels", []), handed.get("labels"))
    # She may write it after she hands the issue on.
    noted = follow(lambda i: "actor=iris" in i.get("notes", ""), 30).get("notes", "")
    check("5 iris's bash has her name", "actor=iris" in noted, noted[-400:])
    otto = session("otto")
    check("5 otto's bash has his", "actor=otto agent=otto" in otto, otto[-400:])
    setting = otto.partition("Setting model")[2][:200]
    check("otto's session took the model of his role", MODEL in setting and "Done" in setting, setting or otto[:400])

    # Runs until the crew stops, while the builder works.
    lisp(f'''(with-current-buffer (agent-workspace-agent-buffer (agent-workspace-agent "otto" "{REPO}/"))
      (agent-shell-insert :text "Run exactly this in bash: touch started; sleep 900; true" :submit t :no-focus t :shell-buffer (current-buffer)))''')

    crew("give", id, "--to", "bob")
    worktree = agents()["bob"]["worktree"]
    fixed = lambda: subprocess.run(["sh", "add.sh", "2", "3"], cwd=worktree, capture_output=True, text=True).stdout.strip() == "5"
    follow(lambda i: i.get("assignee") == "bob" and fixed(), 150)
    until(lambda: agents()["bob"]["state"] != "working", 60, every=0.5)
    follow(lambda i: True, 1)
    bob = session("bob")
    check("4 the builder fixes the cause that the issue names", fixed(), bob[-400:])

    until((Path(agents()["otto"]["worktree"]) / "started").exists, 60)
    now = running(REPO)
    check("6 a command runs as the crew stops", any("sleep 900" in line for line in now), now)
    session("otto")
    lisp(f'(progn (agent-workspace-close "{REPO}/") t)')
    until(lambda: not running(REPO), 15)
    left = running(REPO)
    check("6 no command of the session is left", not left, left)
    check("6 the daemon still runs", daemon.poll() is None)


def close():
    for process in reversed(processes):
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(10)
            except subprocess.TimeoutExpired:
                process.kill()
    kill_left(REPO)
    shutil.rmtree(ROOT)


def out_of_time(*_):
    raise TimeoutError("out of time")


signal.signal(signal.SIGALRM, out_of_time)
try:
    main()
except Exception as error:
    check("the crew's run ends", False, repr(error))
finally:
    signal.alarm(0)
    close()
