# Security

Windolive can see your screen and, in drive mode (the app, after its one-time question), control your mouse and keyboard. Treat it like any tool with those powers.

## Reporting a vulnerability

Please report privately to the maintainers (open a private security advisory on the repository once it is public). Do not open a public issue for vulnerabilities. We aim to reply within 7 days.

## What the project guarantees

- **Disclosure first.** Before the first frame, the app (a dialog) and the command line (a prompt) name every hosted service that will see the screen and wait for consent. Private mode sends one app only. The Windows command line never drives the real mouse and keyboard; the Python CLI injects nothing unless you pass `--live` and confirm.
- **Kill switch.** Esc twice within 1 s stops the run and releases held keys; the app's Quit and Ctrl+C on the command line stop the same way before the process ends. A release Windows refuses stays tracked and is retried before any new input. Real mouse or keyboard input stops the agent, also mid-line. If the low-level hooks cannot be installed the run does not start; if Windows drops them silently, the input they missed is detected (GetLastInputInfo), counted as the user's, and the hooks are installed again.
- **Right window only.** Every window message, and every SendInput batch, is checked against the target (process id and start time) or the window under the click right before it is sent.
- **Confirmation for irreversible actions.** Sending a message or email, deleting, purchases and payments, and entering credentials ask first (the user can turn these off; quitting an app or closing a window or tab still asks). See the Safety section of the README.
- **Passwords stay out.** Password and secure text field values are never read or sent. On Windows a field counts as secret when UI Automation says it is a password field, or when its name, automation id, help text or class reads like one (password, passcode, PIN, OTP, and their Arabic words). Secret fields are painted gray in each frame before it is encoded: in the app in front on a full-screen frame, in the bound app in Private mode. Fields an app does not expose through UI Automation are not covered.

  On macOS (upstream Freefall app, not part of WINDOLIVE) the app also blacks out password fields in every frame before it is encoded. The focused password field is always covered, wherever it is: on the whole screen the focused application's focus is checked (so a prompt in another app's panel counts), in Private mode the shared app's. When the app cannot tell whether the focused element is a password field, cannot read its bounds, or does not have Accessibility access, it sends no frame. Other password fields of the front app (or the shared app) are hidden on a best-effort basis, from a scan refreshed at most every half second. Chrome and other Chromium browsers are asked to expose their page content to Accessibility. When a browser reports the page as the focused element, the app asks the page for its focused element and then for the element at the caret. No frame is sent when the page shows no content to Accessibility, when a read fails, or when neither answers and a check of that page has not yet found it free of password fields. While a session runs, these browsers build accessibility trees, which costs them some CPU and memory. This browser path has not yet been checked on a real Mac, so for now treat password fields in Chrome and other Chromium browsers as best effort. While frames are held for more than about 2 s, the app says why and the agent pauses instead of acting on an old screenshot; if the hold lasts, the run stops and names the cause. Fields an app does not report to Accessibility, custom controls, and the Python-only capture of `windolive run` are not covered.
- **No remote telemetry.** Timing logs are local JSONL files under `runs/`. Nothing is sent anywhere except the model and decision providers you configure.
- **Keys.** Keys come from environment variables, or from the app's Settings, which stores them in `%APPDATA%\Windolive\keys.bin` encrypted for the Windows account (DPAPI). Config files only name the variable. Logs record variable names, never values. Provider error messages are reduced to the error text.
- **One gate.** Hard deny rules (deleting, formatting, download-and-run in a shell) hold with confirmations turned off and with the risk check off; tests run every recorded denied text through the whole gate under those settings. The Rust copy of the gate rules (`clients/brain/gate`) is checked against the Python gate in CI but is not used at run time.
- **Pinned dependencies.** Exact versions in `pyproject.toml`.

## What you should know

- Screenshots of your screen are sent to the model provider you choose, and to the decision provider for risk and verification checks. Use a local server (`ollama:`, `lmstudio:`) if that is not acceptable.
- `runs/*.jsonl` contains the prompts, typed text and model output. Keep it private.
- Windows: Esc twice may not reach WINDOLIVE while a window running as administrator has focus (Windows does not pass that input to a normal process's hooks), and WINDOLIVE's own input into such a window is refused by Windows. Do not run tasks next to elevated windows.
- Windows: a window check and the send it guards are two calls; a window that appears in the microseconds between them can still receive that one message. The model also decides on a screenshot that may be a moment old; the per-message window check is what keeps a click on the intended app.
- To keep an app out of capture entirely, use Private mode with another app (`--private <name>`): only that app's windows are captured.
