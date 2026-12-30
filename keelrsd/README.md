# keelrsd

Talk to a [keelrs](../keelrs) agent from any client of [ACP](https://agentclientprotocol.com) (the Agent Client Protocol).

> **Use it in a throwaway folder only.** The agent has every built-in tool, with no limit and no permission request. Its `bash` can do all that you can, also outside the session's folder.

- `keelrsd serve` is the daemon. It hosts the agent and every conversation.
- `keelrsd acp` is a pipe: it copies bytes between its stdin and stdout and the daemon's socket. The client starts one for each session.

Both use `$HOME/.keelrs/keelrsd.sock`, in a folder that only you can open. There is no configuration and no network port.

## Use

Build it, then start the daemon in a terminal that has the key:

```sh
cargo build --release -p keelrsd
ANTHROPIC_API_KEY=sk-ant-... target/release/keelrsd serve
```

Then let the client run `keelrsd acp`. For example, Emacs with [agent-shell](https://github.com/xenodium/agent-shell):

```elisp
(defun my/keelrs-config ()
  (agent-shell-make-agent-config
   :identifier 'keelrs :mode-line-name "keelrs" :buffer-name "keelrs"
   :shell-prompt "keelrs> " :shell-prompt-regexp "keelrs> "
   :client-maker (lambda (buffer)
     (agent-shell--make-acp-client :command "/path/to/keelrsd"
       :command-params '("acp") :environment-variables nil
       :context-buffer buffer))))
```

`agent-shell--make-acp-client` is a private name of agent-shell, but its built-in agents use it too.

## What it does

- **Methods**: `initialize`, `session/new` (it reads `cwd` and `systemPrompt`), `session/prompt`, `session/cancel`.
- **Messages**: text and resource links. An image, a sound or an embedded file is refused.
- **A failed message** (a wrong key, for example) is an error with the reason. Nothing is retried: send the message again.
- **A closed pipe** does not cancel: the running message goes on to its end.
- **Ctrl-C, SIGTERM or a closed terminal** stops the daemon, and every command that a session runs.

## What it does not do

- It keeps no conversation: all are lost when the daemon stops, and a client cannot open an old one again.
- It ignores `mcpServers`: the agent gets no MCP server.
- It asks for no permission.
