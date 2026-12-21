# Privacy policy

WINDOLIVE has no account and no tracking. The project collects nothing.
The only exception is an anonymous version count, off until you say yes
(below), which sends nothing about you.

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
- **Anonymous version count (opt-in).** Off until you tick "Count me
  anonymously" in Settings or answer yes to the one-time question (asked
  only of setups made before the count existed). Then, at most once a UTC
  day, the app downloads one tiny file from this repository's public
  `count` release on GitHub, named after its version (`v-1.0.0.txt`), and
  on the first day a newer version runs, one more (`up-1.0.0.txt`). The
  request is a plain GET like the update check: two headers (`Accept`,
  `User-Agent: Windolive-count`), no cookies, no body, no id of any kind.
  GitHub's public download count of each file is the whole statistic; the
  project runs no server for it. GitHub sees the connection's IP address,
  as for any download. On your PC the app keeps only the last day and
  version it counted (`%LOCALAPPDATA%\Windolive\updates\count.json`), so
  it counts once a day and can tell an update; unticking the box deletes
  it. `windolive count show` prints exactly what is downloaded;
  `WINDOLIVE_NO_COUNT=1` turns it off for the whole PC. Code:
  `src/windolive/count.py`, `.github/workflows/count.yml`.
- **Local files.** Timing logs and task history stay on your computer.
- **"It got me wrong" list.** Pressing that button on the control bar keeps
  the request and the steps it ran, as text, in
  `%LOCALAPPDATA%\Windolive\missed.txt` (the last 50). What was typed into
  other apps is replaced by its length, and no picture is kept. It is never
  sent: the icon's menu copies it for you to share if you want, or deletes it.
- **Provider policies.** Data you send to a model provider is handled under
  that provider's own privacy policy.
- **Uninstall.** Remove WINDOLIVE from Settings > Apps > Installed apps. Your
  local logs are in your user profile and can be deleted by hand.

Questions: open an issue at https://github.com/mustafabushra/WINDOLIVE/issues.
