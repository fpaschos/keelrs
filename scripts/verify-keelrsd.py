# /// script
# requires-python = ">=3.15"
# dependencies = []
# ///
"""A plain ACP client that uses keelrsd as its user does. scripts/verify.sh runs it.

usage: verify-keelrsd.py <keelrsd> <evidence folder> [case]

Each case gets a HOME, a daemon and session folders of its own, so the cases run
at the same time. The evidence folder gets, per case, each daemon's log and each
client's wire (`>` sent, `<` received). Prints each check as a line of JSON, once
its case ends. The key comes from ANTHROPIC_API_KEY.
"""

import contextlib
import json
import os
import shutil
import signal
import stat
import subprocess
import sys
import tempfile
import threading
import time
import traceback
from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from processes import CREW, kill_left, running, until

KEELRSD = sys.argv[1]
OUT = Path(sys.argv[2])
ANSWER = 90  # seconds a model may take to answer
CLOSED = {"closed": True}


class Case:
    def __init__(self, name):
        self.name = name
        self.checks = []
        # Not in TMPDIR: a socket's path has at most 103 bytes on macOS.
        self.root = Path(tempfile.mkdtemp(prefix="keelrsd-", dir="/tmp")).resolve()
        self.home = self.root / "home"
        self.home.mkdir()
        self.socket = self.home / ".keelrs" / "keelrsd.sock"
        self.daemons = []
        self.clients = []

    def check(self, name, ok, detail=""):
        self.checks.append({"name": f"{self.name}: {name}", "ok": bool(ok), "detail": str(detail)[:300]})

    def env(self, **changes):
        env = {**os.environ, "HOME": str(self.home), **dict.fromkeys(CREW), **changes}
        return {name: value for name, value in env.items() if value is not None}

    def serve(self, **env):
        """Starts `keelrsd serve`, and waits until it takes a connection or ends."""
        log = OUT / f"{self.name}-serve-{len(self.daemons) + 1}.log"
        with log.open("w") as out:
            daemon = subprocess.Popen(
                [KEELRSD, "serve"], env=self.env(**env), stdin=subprocess.DEVNULL, stdout=out, stderr=out
            )
        daemon.log = log
        self.daemons.append(daemon)
        until(lambda: daemon.poll() is not None or "listening" in log.read_text(), 10)
        return daemon

    def client(self, **env):
        client = Client(self, len(self.clients) + 1, env)
        self.clients.append(client)
        return client

    def folder(self, name):
        folder = self.root / name
        folder.mkdir()
        return folder

    def close(self):
        for client in self.clients:
            client.kill()
        for daemon in self.daemons:
            if daemon.poll() is None:
                daemon.terminate()
                daemon.wait(10)
        kill_left(self.root)
        shutil.rmtree(self.root)


class Client:
    """One `keelrsd acp` and the JSON lines on its stdin and stdout."""

    def __init__(self, case, n, env):
        self.wire = (OUT / f"{case.name}-client-{n}.jsonl").open("w")
        self.errors = OUT / f"{case.name}-client-{n}.stderr.log"
        with self.errors.open("w") as errors:
            self.pipe = subprocess.Popen(
                [KEELRSD, "acp"], env=case.env(ANTHROPIC_API_KEY=None, **env),
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=errors, text=True,
            )
        self.ids = 0
        self.answers = {}
        self.arrived = threading.Condition()
        self.updates = []
        self.not_json = []
        self.reader = threading.Thread(target=self.read, daemon=True)
        self.reader.start()

    def read(self):
        for line in self.pipe.stdout:
            self.wire.write(f"< {line}")
            self.wire.flush()
            with self.arrived:
                try:
                    message = json.loads(line)
                except ValueError:
                    self.not_json.append(line)
                    continue
                if message.get("method") == "session/update":
                    self.updates.append(message["params"])
                elif "id" in message:
                    self.answers[message["id"]] = message
                self.arrived.notify_all()
        with self.arrived:
            self.answers.setdefault("closed", CLOSED)
            self.arrived.notify_all()

    def send(self, message):
        line = json.dumps({"jsonrpc": "2.0", **message})
        self.wire.write(f"> {line}\n")
        self.wire.flush()
        self.pipe.stdin.write(line + "\n")
        self.pipe.stdin.flush()

    def ask(self, method, params):
        self.ids += 1
        self.send({"id": self.ids, "method": method, "params": params})
        return self.ids

    def answer(self, id, seconds=ANSWER):
        with self.arrived:
            self.arrived.wait_for(lambda: id in self.answers or "closed" in self.answers, seconds)
            return self.answers.get(id) or self.answers.get("closed") or {"timeout": True}

    def call(self, method, params, seconds=ANSWER):
        return self.answer(self.ask(method, params), seconds)

    def session(self, folder, system=None):
        """Opens a session in `folder`; its id."""
        self.hello = self.call("initialize", {"protocolVersion": 1, "clientCapabilities": {}}, 10)
        params = {"cwd": str(folder), "mcpServers": []}
        if system:
            params["systemPrompt"] = {"mode": "append", "content": [{"type": "text", "text": system}]}
        opened = self.call("session/new", params, 10)
        return opened.get("result", {}).get("sessionId") or f"none: {opened}"

    def prompt(self, session, text):
        """Sends `text`; the request's id."""
        return self.ask("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": text}]})

    def text(self, session, kind="agent_message_chunk"):
        """What the agent wrote in `session`, or its thinking."""
        return "".join(u["update"]["content"]["text"] for u in self.of(session, kind))

    def of(self, session, kind):
        with self.arrived:
            return [u for u in self.updates if u["sessionId"] == session and u["update"]["sessionUpdate"] == kind]

    def output(self, session):
        """What the tools printed in `session`."""
        return "".join(
            part["content"]["text"]
            for u in self.of(session, "tool_call_update")
            for part in u["update"].get("content") or []
        )

    def kill(self):
        self.pipe.kill()
        self.pipe.wait()
        with contextlib.suppress(BrokenPipeError):
            self.pipe.stdin.close()
        self.reader.join(5)
        self.wire.close()


class Provider:
    """A model provider on localhost, which answers each request with the next of `replies`.

    A reply is an HTTP status and a `retry-after`, None for a connection that drops,
    or the content blocks of a message.
    """

    def __init__(self, case):
        self.replies = []
        self.requests = 0
        self.body = None
        self.log = (OUT / f"{case.name}-provider.log").open("w")
        provider = self

        class Handler(BaseHTTPRequestHandler):
            def do_POST(self):
                provider.body = json.loads(self.rfile.read(int(self.headers["content-length"])))
                provider.requests += 1
                reply = provider.replies.pop(0) if provider.replies else (500, None)
                provider.log.write(f"{time.monotonic():.2f} request {provider.requests}: {reply}\n")
                provider.log.flush()
                if isinstance(reply, list):
                    self.reply(200, None, reply)
                elif reply:
                    self.reply(*reply)

            def reply(self, status, wait, content=({"type": "text", "text": "pelican"},)):
                body = {"type": "error", "error": {"type": "mock_error", "message": f"mock {status}"}}
                if status == 200:
                    body = {
                        "id": "m1", "type": "message", "role": "assistant", "model": "claude-sonnet-5-5",
                        "content": content, "stop_reason": "end_turn",
                        "stop_sequence": None, "usage": {"input_tokens": 1, "output_tokens": 1},
                    }
                body = json.dumps(body).encode()
                self.send_response(status)
                self.send_header("content-type", "application/json")
                self.send_header("content-length", str(len(body)))
                if wait is not None:
                    self.send_header("retry-after", str(wait))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *_):
                pass

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.url = f"http://127.0.0.1:{self.server.server_port}"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def script(self, *replies):
        self.replies, self.requests = list(replies), 0

    def close(self):
        self.server.shutdown()
        self.server.server_close()
        self.log.close()


def run(command):
    return f"Call the bash tool one time with exactly this command, and no timeout:\n\n{command}\n\nThen reply with the word done."


def stop_reason(answer):
    return answer.get("result", {}).get("stopReason")


def warnings(daemon):
    return [line for line in daemon.log.read_text().splitlines() if "WARN" in line]


def start_command(case, client, session, folder, command):
    """Asks for `command`, which must create `started`; the prompt's id once it runs."""
    id = client.prompt(session, run(command))
    case.check("the command runs", until((folder / "started").exists, ANSWER), command)
    return id


def answers(case, name, client=None):
    """Checks that the daemon answers a message, from a new client unless given one."""
    client = client or case.client()
    session = client.session(case.folder(name.replace(" ", "-")))
    answer = client.answer(client.prompt(session, "Reply with the word pelican."))
    ok = stop_reason(answer) == "end_turn" and "pelican" in client.text(session).lower()
    case.check(name, ok, client.text(session) or answer)


def talk(case):
    """Messages, commands, two sessions, a second client, the system prompt, who may open the socket."""
    os.umask(0o022)
    case.serve()
    keelrs = case.socket.parent
    modes = [oct(stat.S_IMODE(p.stat().st_mode)) for p in (keelrs, case.socket)]
    case.check("only the user has access to the folder and the socket", modes == ["0o700", "0o600"], modes)

    first = case.client()
    answers(case, "a message is answered", first)
    capabilities = first.hello["result"]["agentCapabilities"]
    case.check("systemPrompt is advertised", "systemPrompt" in capabilities.get("sessionCapabilities", {}), capabilities)

    one, two = case.folder("one"), case.folder("two")
    sessions = [first.session(one), first.session(two)]
    ids = [first.prompt(session, run("pwd; touch was-here")) for session in sessions]
    for session, id, folder in zip(sessions, ids, (one, two)):
        answer = first.answer(id)
        calls = first.of(session, "tool_call")
        updates = first.of(session, "tool_call_update")
        case.check(f"{folder.name}: the prompt ends", stop_reason(answer) == "end_turn", answer)
        call = calls[0]["update"] if calls else {}
        shown = call.get("title") == "pwd; touch was-here" and call.get("kind") == "execute" and "rawInput" in call
        case.check(f"{folder.name}: the user sees the command", shown, call)
        same = [u["update"]["toolCallId"] for u in updates] == [c["update"]["toolCallId"] for c in calls]
        done = all(u["update"]["status"] == "completed" for u in updates)
        case.check(f"{folder.name}: each call has its result", same and done and updates, updates)
        case.check(f"{folder.name}: its output is its own folder", str(folder) in first.output(session).splitlines(), first.output(session))
        case.check(f"{folder.name}: it ran there", (folder / "was-here").exists())

    first.pipe.stdin.close()
    case.check("the pipe ends when its client closes it", until(lambda: first.pipe.poll() is not None, 5), first.pipe.poll())
    second = case.client()
    session = second.session(case.folder("three"), "Your name is Kingfisher. Give it when asked.")
    answer = second.answer(second.prompt(session, "What is your name?"))
    case.check("a new client's session gets its system prompt", "kingfisher" in second.text(session).lower(), second.text(session) or answer)
    case.check("stdout is JSON lines only", not first.not_json + second.not_json, first.not_json + second.not_json)


def cancel(case):
    """A cancel, for a command that stops at SIGTERM and one that ignores it."""
    case.serve()
    client = case.client()
    for name, trap in (("polite", ""), ("stubborn", "trap '' TERM; ")):
        folder = case.folder(name)
        session = client.session(folder)
        id = start_command(case, client, session, folder, f"{trap}touch started; sleep 300; true")
        shown = running(folder)
        case.check(f"{name}: ps shows the command", any("sleep 300" in line for line in shown), shown)
        client.send({"method": "session/cancel", "params": {"sessionId": session}})
        answer = client.answer(id, 5)
        case.check(f"{name}: the prompt ends as cancelled", stop_reason(answer) == "cancelled", answer)
        gone = until(lambda: not running(folder), 3)
        case.check(f"{name}: the command is gone within 3 s", gone, running(folder))
        answer = client.answer(client.prompt(session, "Reply with the word pelican."))
        case.check(f"{name}: the session goes on", stop_reason(answer) == "end_turn", answer)


def stop(case):
    """Each signal that stops the daemon, with a command that ignores SIGTERM and a background one."""
    for sent in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        daemon, client = case.serve(), case.client()
        folder = case.folder(sent.name)
        session = client.session(folder)
        start_command(case, client, session, folder, "trap '' TERM; sleep 301 & touch started; sleep 300; true")
        shown = running(folder)
        both = all(any(line.endswith(sleep) for line in shown) for sleep in ("sleep 300", "sleep 301"))
        case.check(f"{sent.name}: ps shows both", both, shown)
        daemon.send_signal(sent)
        case.check(f"{sent.name}: the daemon ends with 0", until(lambda: daemon.poll() is not None, 10) and daemon.poll() == 0, daemon.poll())
        left = running(folder)
        case.check(f"{sent.name}: no process is left", not left, left)
        case.check(f"{sent.name}: the pipe ends", until(lambda: client.pipe.poll() is not None, 5))


def failure(case):
    """A wrong key, no key, and what a client gets wrong."""
    for name, key in (("wrong key", "sk-ant-wrong"), ("no key", None)):
        daemon = case.serve(ANTHROPIC_API_KEY=key)
        client = case.client()
        session = client.session(case.folder(name.replace(" ", "-")))
        for turn in ("first", "second"):
            message = client.answer(client.prompt(session, "Hello")).get("error", {}).get("message", "")
            reason = "ANTHROPIC_API_KEY" in message if key is None else "401" in message or "authentication" in message.lower()
            case.check(f"{name}: the {turn} message gets the reason", reason, message)
        other = case.client()
        opened = other.session(case.folder(name.replace(" ", "-") + "-other"))
        case.check(f"{name}: the daemon still answers", not opened.startswith("none"), opened)
        if key is None:
            for bad in ({"cwd": "relative"}, {"cwd": str(case.root / "missing")}):
                answer = other.call("session/new", {**bad, "mcpServers": []}, 10)
                case.check(f"a session in {bad['cwd'].rsplit('/', 1)[-1]} is refused", answer.get("error", {}).get("message"), answer)
            answer = other.call("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": "Hello"}]}, 10)
            case.check("another client's session is refused", "error" in answer, answer)
        daemon.terminate()
        daemon.wait(10)


def retry(case):
    """A provider with temporary errors, a long wait, errors that last, and a cancel during a wait."""
    provider = Provider(case)
    try:
        case.serve(ANTHROPIC_BASE_URL=provider.url, ANTHROPIC_API_KEY="mock")
        client = case.client()
        ok, slow_down = (200, None), (429, 0)
        for name, replies, requests in (
            ("429 once", [(429, 1), ok], 2),
            ("one dropped connection", [None, ok], 2),
            ("429 three times", [slow_down] * 3 + [ok], 4),
            ("429 four times", [slow_down] * 4 + [ok], 4),
            ("429 that asks for 5 hours", [(429, 18000), ok], 1),
            ("400", [(400, None), ok], 1),
            ("401", [(401, None), ok], 1),
        ):
            provider.script(*replies)
            session = client.session(case.folder(name.replace(" ", "-")))
            began = time.monotonic()
            answer = client.answer(client.prompt(session, "Hello"), 30)
            took = time.monotonic() - began
            if requests == len(replies):
                case.check(f"{name}: the user gets the reply", client.text(session) == "pelican", client.text(session) or answer)
            else:
                message = answer.get("error", {}).get("message", "")
                case.check(f"{name}: the user gets the error", f"mock {replies[0][0]}" in message, message or answer)
            case.check(f"{name}: {requests} requests", provider.requests == requests, provider.requests)
            if requests == 1:
                case.check(f"{name}: at once", took < 5, f"{took:.1f} s")

        provider.script((429, 60), ok)
        session = client.session(case.folder("cancelled"))
        id = client.prompt(session, "Hello")
        case.check("cancel: the provider asks for a wait", until(lambda: provider.requests == 1, 10), provider.requests)
        time.sleep(0.5)
        case.check("cancel: the prompt waits", id not in client.answers, client.answers.get(id))
        client.send({"method": "session/cancel", "params": {"sessionId": session}})
        answer = client.answer(id, 2)
        case.check("cancel: the prompt ends as cancelled within 2 s", stop_reason(answer) == "cancelled", answer)
        case.check("cancel: no more requests", provider.requests == 1, provider.requests)
        answer = client.answer(client.prompt(session, "Hello"), 30)
        case.check("cancel: the session goes on", stop_reason(answer) == "end_turn", answer)
    finally:
        provider.close()


def thinking(case):
    """What the user sees of the model's thinking, and the level that a model gets."""
    haiku = "anthropic/claude-haiku-4-5"

    daemon, client = case.serve(), case.client()
    session = client.session(case.folder("shown"))
    # At `low`, the model thinks only when a question is this hard.
    puzzle = "Find the number of ordered triples (a, b, c) of positive integers with a + b + c = 60 and lcm(a, b, c) = 60. Use no tool. Reply with the number only."
    answer = client.answer(client.prompt(session, puzzle))
    kinds = [u["update"]["sessionUpdate"] for u in client.updates if u["sessionId"] == session]
    thought = client.text(session, "agent_thought_chunk")
    case.check("the user sees the thinking", thought.strip(), thought or answer)
    before = "agent_message_chunk" in kinds and "agent_thought_chunk" in kinds[: kinds.index("agent_message_chunk")]
    case.check("before the answer", before and "6" in client.text(session), [kinds, client.text(session)])
    case.check("the default model takes the level: no warning", not warnings(daemon), warnings(daemon))

    session = client.session(case.folder("haiku"))
    client.call("session/set_model", {"sessionId": session, "modelId": haiku}, 10)
    # Two turns, and still one warning.
    answer = client.answer(client.prompt(session, run("pwd")))
    case.check("a model with no level answers", stop_reason(answer) == "end_turn" and client.text(session), answer)
    warned = warnings(daemon)
    named = len(warned) == 1 and haiku in warned[0] and "low" in warned[0]
    case.check("one warning names the model and the level", named, warned)
    daemon.terminate()
    daemon.wait(10)

    provider = Provider(case)

    def asked_for():
        return {key: provider.body[key] for key in ("thinking", "output_config") if key in provider.body}

    try:
        daemon = case.serve(ANTHROPIC_BASE_URL=provider.url, ANTHROPIC_API_KEY="mock")
        client = case.client()
        text = {"type": "text", "text": "pelican"}
        for name, hidden in (
            ("empty", {"type": "thinking", "thinking": "", "signature": "c2ln"}),
            ("redacted", {"type": "redacted_thinking", "data": "ZGF0YQ=="}),
        ):
            provider.script([hidden, text])
            session = client.session(case.folder(name))
            answer = client.answer(client.prompt(session, "Hello"), 30)
            shown = client.of(session, "agent_thought_chunk")
            case.check(f"{name} thinking: the user gets no thought", not shown, shown)
            case.check(f"{name} thinking: the user gets the answer", client.text(session) == "pelican", client.text(session) or answer)
        sent = asked_for()
        asked = sent.get("thinking", {}).get("display") == "summarized" and sent.get("output_config") == {"effort": "low"}
        case.check("the default model is asked for low and for readable thinking", asked, sent)
        case.check("and no warning", not warnings(daemon), warnings(daemon))

        provider.script([text])
        session = client.session(case.folder("mock-haiku"))
        client.call("session/set_model", {"sessionId": session, "modelId": haiku}, 10)
        client.answer(client.prompt(session, "Hello"), 30)
        case.check("a model with no level is sent none", provider.requests == 1 and not asked_for(), asked_for())
    finally:
        provider.close()


def effort(case):
    """The level that a client chooses: what it is offered, when it is taken, and what the model gets."""
    names = ["off", "minimal", "low", "medium", "high", "xhigh", "max"]
    provider = Provider(case)
    provider.script(*[(200, None)] * 5)
    try:
        daemon = case.serve(ANTHROPIC_BASE_URL=provider.url, ANTHROPIC_API_KEY="mock")
        client = case.client()

        def opened(name):
            session = client.session(case.folder(name))
            return session, client.answer(client.ids).get("result", {})

        def set_to(session, value, option="effort"):
            return client.call("session/set_config_option", {"sessionId": session, "configId": option, "value": value}, 10)

        def shown(result):
            """The level that `result` shows, when it has the whole option."""
            options = result.get("configOptions") or [{}]
            offered = [option["value"] for option in options[0].get("options", [])]
            whole = len(options) == 1 and options[0].get("id") == "effort" and options[0].get("category") == "thought_level"
            return options[0]["currentValue"] if whole and offered == names else None

        def sent(session):
            """The level that the model is asked for, for a message that is answered."""
            answer = client.answer(client.prompt(session, "Hello"), 30)
            level = (provider.body or {}).get("output_config", {}).get("effort")
            return level if stop_reason(answer) == "end_turn" else answer

        session, result = opened("chosen")
        case.check("a new session offers the seven levels, at low", shown(result) == "low", result)
        answer = set_to(session, "high")
        case.check("high is taken before the first message", shown(answer.get("result", {})) == "high", answer)
        for value, option in (("huge", "effort"), ("HIGH", "effort"), ("low", "colour")):
            answer = set_to(session, value, option)
            wrong = value if option == "effort" else option
            case.check(f"{option} {value} is refused by name", wrong in answer.get("error", {}).get("message", ""), answer)
        client.call("session/set_model", {"sessionId": session, "modelId": "anthropic/claude-opus-4-6"}, 10)
        level = sent(session)
        used = level == "high" and provider.body["model"] == "claude-opus-4-6"
        case.check("the model gets high, also after refusals and a new model", used, level)
        answer = set_to(session, "low")
        case.check("after the first message it is refused", "first message" in answer.get("error", {}).get("message", ""), answer)
        level = sent(session)
        case.check("and the next message is answered, at high", level == "high", level)

        other, result = opened("other")
        case.check("another session is at low", shown(result) == "low" and sent(other) == "low", result)
        warned = warnings(daemon)
        case.check("no warning so far", not warned, warned)

        session, _ = opened("adjusted")
        client.call("session/set_model", {"sessionId": session, "modelId": "anthropic/claude-opus-4-5"}, 10)
        answer = set_to(session, "max")
        case.check("max is shown as asked", shown(answer.get("result", {})) == "max", answer)
        level = sent(session)
        case.check("Claude Opus 4.5 answers at high", level == "high", level)
        warned = warnings(daemon)
        named = len(warned) == 1 and "max" in warned[0] and "high" in warned[0]
        case.check("one warning names max and high", named, warned)
    finally:
        provider.close()


def start(case):
    """A pipe with no daemon, a second daemon, and one after a killed daemon."""
    lonely = case.client()
    case.check("without a daemon the pipe fails", until(lambda: lonely.pipe.poll(), 5), lonely.pipe.poll())
    case.check("and says why", "keelrsd serve" in lonely.errors.read_text(), lonely.errors.read_text())
    first, second = case.serve(), case.serve()
    case.check("a second daemon is refused", second.poll() not in (None, 0), second.poll())
    case.check("with the reason", "already" in second.log.read_text(), second.log.read_text())
    answers(case, "the first still answers")
    first.kill()
    first.wait()
    case.check("the killed daemon left its socket", case.socket.exists())
    third = case.serve()
    case.check("the next daemon starts", third.poll() is None, third.log.read_text())
    answers(case, "and answers")


def detach(case):
    """A client that closes its pipe while a command runs, and one that is killed."""
    daemon = case.serve()
    folders = {name: case.folder(name) for name in ("closed", "killed")}
    for name, folder in folders.items():
        client = case.client()
        session = client.session(folder)
        start_command(case, client, session, folder, "touch started; sleep 6; touch finished")
        if name == "closed":
            client.pipe.stdin.close()
            client.pipe.wait(5)
        else:
            client.kill()
        case.check(f"{name}: the pipe is gone while the command runs", not (folder / "finished").exists())
    for name, folder in folders.items():
        answers(case, f"{name}: the daemon answers")
        case.check(f"{name}: the command finishes", until((folder / "finished").exists, 10))
    case.check("the daemon runs", daemon.poll() is None)


def crew(case):
    """Two agents of a crew: each one's variables, its model, and its end."""
    daemon = case.serve()
    show = "; ".join(f'echo "{name}=${name}"' for name in (*CREW, "NOT_THE_CREWS"))
    agents = {}
    for name in ("iris", "otto"):
        given = dict(zip(CREW, (name, f"/{name}/.beads", name, f"/{name}")))
        client = case.client(**given, NOT_THE_CREWS="seen")
        agents[name] = client, client.session(case.folder(name)), given
    outsider = case.client()
    alone = outsider.session(case.folder("outsider"))
    asked = outsider.prompt(alone, run(show))
    ids = {name: client.prompt(session, run(show)) for name, (client, session, _) in agents.items()}
    for name, (client, session, given) in agents.items():
        answer = client.answer(ids[name])
        lines = client.output(session).splitlines()
        own = all(f"{key}={value}" in lines for key, value in given.items())
        case.check(f"{name}: bash has its own four variables", own, lines or answer)
        case.check(f"{name}: and no other of the pipe's", "NOT_THE_CREWS=" in lines, lines)
    outsider.answer(asked)
    lines = outsider.output(alone).splitlines()
    case.check("a client of no crew has none", all(f"{key}=" in lines for key in CREW), lines)

    client = case.client()
    session = client.session(case.folder("model"))
    model = {"sessionId": session, "modelId": "no-such-provider/model"}
    answer = client.call("session/set_model", model, 10)
    case.check("a model is accepted before the first message", "result" in answer, answer)
    answer = client.answer(client.prompt(session, "Hello"))
    case.check("and the session uses it", "no-such-provider" in str(answer.get("error")), answer)
    answer = client.call("session/set_model", model, 10)
    case.check("after the first message it is refused", "first message" in str(answer.get("error")), answer)

    client = agents["iris"][0]
    folder = case.folder("stopped")
    session = client.session(folder)
    start_command(case, client, session, folder, "touch started; sleep 5; touch finished")
    client.pipe.terminate()
    case.check("when the crew stops, its command is gone within 3 s", until(lambda: not running(folder), 3), running(folder))
    ended = time.monotonic() + 5
    client, session, _ = agents["otto"]
    answer = client.answer(client.prompt(session, "Reply with the word pelican."))
    case.check("the other agent goes on", stop_reason(answer) == "end_turn", answer)
    time.sleep(max(0, ended - time.monotonic()))
    case.check("it did not finish", not (folder / "finished").exists())
    case.check("the daemon runs", daemon.poll() is None)


def cleanup(case):
    """What the end of a case kills, next to an unrelated job that runs the same command."""
    ended = Case("ended")
    command = ["sleep", "300"]
    leftover = subprocess.Popen(command, cwd=ended.folder("session"), start_new_session=True)
    job = subprocess.Popen(command)
    try:
        ended.close()
        case.check("a command left behind is killed", until(lambda: leftover.poll() is not None, 5), leftover.poll())
        case.check("an unrelated job goes on", not until(lambda: job.poll() is not None, 0.5), job.poll())
    finally:
        for process in (leftover, job):
            process.kill()
            process.wait()


CASES = {f.__name__: f for f in (talk, cancel, stop, failure, retry, thinking, effort, start, detach, crew, cleanup)}


def main(names):
    cases = []

    def judge(name):
        case = Case(name)
        cases.append(case)
        try:
            CASES[name](case)
        except Exception:
            case.check("the case ends", False, traceback.format_exc()[-300:])
        finally:
            case.close()
        print("\n".join(map(json.dumps, case.checks)), flush=True)

    def out_of_time(*_):
        """At verify.sh's alarm: no daemon or command of a case stays behind."""
        for case in cases:
            with contextlib.suppress(Exception):  # its own thread may be closing it
                case.close()
        os._exit(128 + signal.SIGALRM)

    signal.signal(signal.SIGALRM, out_of_time)
    with ThreadPoolExecutor(len(names)) as pool:
        list(pool.map(judge, names))


if len(sys.argv) > 3 and sys.argv[3] not in CASES:
    sys.exit(f"no case {sys.argv[3]}: {', '.join(CASES)}")
main(sys.argv[3:4] or list(CASES))
