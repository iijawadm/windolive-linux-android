# Privacy policy

WINDOLIVE has no telemetry and no account. The project collects no data.

- **What WINDOLIVE sends, and to whom.** While a task runs, WINDOLIVE sends
  screen frames, the text of the app being acted on (never password fields),
  your typed task and, when you use push to talk, your voice, to the model
  providers **you** configure (for example OpenAI, Anthropic, Google, OpenRouter
  or DeepSeek). Before the first frame, it names every hosted service that will
  receive it and waits for your consent. With a local model (Ollama, LM Studio,
  vLLM) nothing leaves your computer.
- **Keys** are read from environment variables when needed and never written
  to disk or logs.
- **Update check.** Only when you run `windolive update`: one anonymous request to the GitHub releases API, with no machine or user id.
- **Local files.** Timing logs and task history stay on your computer.
- **Provider policies.** Data you send to a model provider is handled under
  that provider's own privacy policy.
- **Uninstall.** Remove WINDOLIVE from Settings > Apps > Installed apps. Your
  local logs are in your user profile and can be deleted by hand.

Questions: open an issue at https://github.com/mustafabushra/WINDOLIVE/issues.
