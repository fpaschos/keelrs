# keelrsd

Talk to a [keelrs](../keelrs) agent from any client of [ACP](https://agentclientprotocol.com) (the Agent Client Protocol).

> **Use it in a throwaway folder only.** The agent has every built-in tool, with no limit and no permission request. Its `bash` can do all that you can, also outside the session's folder.

- `keelrsd serve` is the daemon. It hosts the agent and every conversation.
- `keelrsd acp` is a pipe: it copies bytes between its stdin and stdout and the daemon's socket. The client starts one for each session. Before that, it gives the daemon the variables of its [crew](#in-a-crew), if it has any.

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

## In a crew

[agent-workspace](https://github.com/smyrgeorge/agent-workspace) runs a crew of coding agents on one project, from Emacs. A keelrs agent can have a role in it, next to Claude Code. Use it in a throwaway repository only.

1. Add the kind `keelrs` to your Emacs configuration, after `my/keelrs-config` from above:

   ```elisp
   (with-eval-after-load 'agent-workspace-session
     (add-to-list 'agent-workspace-kinds '(keelrs :config my/keelrs-config)))
   ```

2. Copy the `investigator` role that agent-workspace ships to `.agent-workspace/roles/investigator.md` in your project (`M-x agent-workspace-copy-role`), and add this line to its front matter:

   ```yaml
   kind: keelrs
   ```

3. Start the daemon in a terminal of your own, not in an agent's shell: agent-workspace takes a command below an agent's process for that agent's. `bd`, `git` and `emacsclient` must be on that terminal's `PATH`.

What is different for an agent of a crew:

- **Variables**: the session's commands get `BEADS_ACTOR`, `BEADS_DIR`, `AGENT_WORKSPACE_AGENT` and `AGENT_WORKSPACE_PROJECT` from the crew, and nothing else from the pipe's environment.
- **Tools**: the role's `tools` and `deny` have no effect yet. The agent has every built-in tool.
- **Model**: a `model:` in the role is a keelrs id, such as `anthropic/claude-sonnet-5-5`.
- **Effort**: an `effort:` in the role, next to `model:`, is the agent's [thinking level](#what-it-does), such as `effort: high`. agent-workspace does not read this line itself: it warns `unknown key effort`, and the level stays `low`. Your own configuration must give it to agent-shell, as `thought_level` in the `:default-config-options` of the agent's config.
- **The end**: a closed pipe cancels the running message, and stops its command. The crew ends an agent so, and gives its issue to another.

## What it does

- **Methods**: `initialize`, `session/new` (it reads `cwd` and `systemPrompt`), `session/prompt`, `session/cancel`, and, before the first message, `session/set_model` and `session/set_config_option`.
- **Messages**: text and resource links. An image, a sound or an embedded file is refused.
- **Thinking**: the client shows what the model thinks, before its answer. A session starts at the level `low`, where Claude thinks only when a question is hard. The session option `effort` sets another one before the first message: `off`, `minimal`, `low`, `medium`, `high`, `xhigh` or `max`. A new model does not change it. Every model is offered all seven. A model that does not accept the level gets the nearest one, or none (Claude Haiku 4.5), and the daemon's log has a warning for each message; the option still shows the level you asked for. Text comes from Anthropic's models with adaptive thinking, such as Claude Sonnet 5.5: others may show none.
- **A failed message** (a wrong key, for example) is an error with the reason. Nothing is retried: send the message again.
- **A closed pipe** does not cancel: the running message goes on to its end. In a [crew](#in-a-crew) it cancels.
- **Ctrl-C, SIGTERM or a closed terminal** stops the daemon, and every command that a session runs.

## What it does not do

- It keeps no conversation: all are lost when the daemon stops, and a client cannot open an old one again.
- It ignores `mcpServers`: the agent gets no MCP server.
- It asks for no permission.
