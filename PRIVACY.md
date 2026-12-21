# Privacy policy

WINDOLIVE has no telemetry and no account. The project collects no data.

- **What WINDOLIVE sends, and to whom.** While a task runs, WINDOLIVE sends
  screen frames, the text of the app being acted on (never password fields),
  your typed task and, when you use push to talk, your voice, to the model
  providers **you** configure (for example OpenAI, Anthropic, Google, OpenRouter
  or DeepSeek). Before the first frame, it names every hosted service that will
  receive it and waits for your consent. With a local model (Ollama, LM Studio,
  vLLM) nothing leaves your computer.
- **Keys** come from environment variables or from the app's Settings, which
  keeps them in `%APPDATA%\Windolive\keys.bin`, encrypted for your Windows
  account (DPAPI). They are never written to logs.
- **Password fields.** Their values are never read or sent, and the app paints
  them gray in screen frames before a frame leaves your computer (fields the
  app in front reports through UI Automation; see the README's Known limits).
- **Update check.** The app checks 2 minutes after it starts and then every
  12 hours (turn it off with the environment variable `WINDOLIVE_NO_UPDATE=1`);
  `windolive update` checks once. Each check is one anonymous GET to the GitHub
  releases API, with two headers (`Accept`, `User-Agent: Windolive-update-check`)
  and no machine or user id. Downloads come from GitHub's release servers.
- **Local files.** Timing logs and task history stay on your computer.
- **Provider policies.** Data you send to a model provider is handled under
  that provider's own privacy policy.
- **Uninstall.** Remove WINDOLIVE from Settings > Apps > Installed apps. Your
  local logs are in your user profile and can be deleted by hand.

Questions: open an issue at https://github.com/mustafabushra/WINDOLIVE/issues.
