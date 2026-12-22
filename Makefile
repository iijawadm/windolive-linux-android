# WINDOLIVE: one-word entry points. Everything stays inside this folder (.venv, clients/target).
# On Windows, run these from Git Bash, or use the PowerShell commands in README.md.
PY := .venv/bin/python
CLI := $(PY) -m windolive.cli
CLIENTS := clients/Cargo.toml

.PHONY: help venv brain doctor demo client-demo test test-brain test-clients test-windows check-windows test-protocol test-gate-parity test-lines-parity build-clients clean

help:
	@echo "make venv          the Python brain in .venv"
	@echo "make demo          safe dry run in the terminal with the scripted demo model (no key)"
	@echo "make client-demo   the Windows client with fake backends against a demo brain (any OS)"
	@echo "make brain         run the brain on ws://127.0.0.1:8765"
	@echo "make doctor        check keys and models, with fixes in plain words"
	@echo "make test          brain tests and every Rust client test"
	@echo "make check-windows type-check the real Windows backends from any OS"
	@echo "make build-clients release build of windolive-windows"
	@echo "make ci            the merge gate: lint, schema, tests with coverage, Rust, security (what CI runs)"
	@echo "make fmt           format Python (ruff) and Rust (cargo fmt), and apply safe lint fixes"
	@echo "make clean         remove .venv and build output"
	@echo "Windows installer: pwsh clients/windows/packaging/build-msi.ps1 (on Windows)"

venv:
	@if [ ! -x $(PY) ]; then if command -v uv >/dev/null 2>&1; then uv venv --quiet --python ">=3.11" .venv; else python3 -m venv .venv; fi; fi
	@if command -v uv >/dev/null 2>&1; then uv pip install --quiet --python $(PY) -e '.[dev]'; else $(PY) -m pip install --quiet --disable-pip-version-check -e '.[dev]'; fi

brain: venv
	$(CLI) serve

doctor: venv
	$(CLI) doctor

demo: venv  
	$(CLI) run --provider fake:demo --decider local --text "show me a dry run"

# Starts a demo brain in the background, runs the client against it with fake backends, stops the brain.
client-demo: venv
	@$(CLI) serve --provider fake:demo --decider local & pid=$$!; sleep 3; \
	cargo run --locked --manifest-path $(CLIENTS) -p windolive-windows --bin windolive-windows -- --fake --text "show me a dry run"; \
	status=$$?; kill $$pid; exit $$status

test: test-brain test-clients

test-brain: venv
	$(PY) -m pytest -p no:cacheprovider

test-protocol: venv
	$(PY) -m pytest -p no:cacheprovider tests/test_protocol_spec.py
	cargo test --locked --manifest-path $(CLIENTS) -p windolive-client-core --test spec
	cargo test --locked --manifest-path $(CLIENTS) -p windolive-protocol --test spec

# The Rust safety gate against the Python gate's verdicts.
test-gate-parity: venv
	$(PY) -m pytest -p no:cacheprovider tests/test_gate_parity_fixture.py
	cargo test --locked --manifest-path $(CLIENTS) -p windolive-gate
	cargo test --locked --release --manifest-path $(CLIENTS) -p windolive-gate --test backtracking

# The Rust line parser against the Python parser.
test-lines-parity: venv
	$(PY) -m pytest -p no:cacheprovider tests/test_lines_parity_fixture.py
	cargo test --locked --manifest-path $(CLIENTS) -p windolive-pycompat -p windolive-lines

test-clients: venv
	WINDOLIVE_PYTHON=$(abspath $(PY)) cargo test --locked --manifest-path $(CLIENTS)

test-windows:
	cargo test --locked --manifest-path $(CLIENTS) -p windolive-windows

# The Windows backends type-check from any OS (no linker needed).
RUST_TOOLCHAIN := 1.98.1
WINDOWS_TARGET := x86_64-pc-windows-msvc

check-windows:
	rustup target add $(WINDOWS_TARGET)
	cargo clippy --locked --manifest-path $(CLIENTS) -p windolive-windows -p windolive-client-core --target $(WINDOWS_TARGET) --all-targets -- -D warnings

build-clients:
	cargo build --locked --release --manifest-path $(CLIENTS)

clean:
	rm -rf .venv clients/target dist .scratch

# ---------------------------------------------------------------- CI gate (CONTRIBUTING.md: The merge gate)
# `make ci` runs what CI runs, in this order, and stops at the first problem.
# Each CI job runs one of the ci-* targets below (Windows jobs run the same
# pytest and cargo commands directly, since this Makefile uses .venv/bin).
# Tools are pinned and checksum-verified into .tools/ by scripts/ci/tools.sh;
# Rust comes from rustup's pinned toolchain, never a Homebrew cargo on PATH.
TOOLS_BIN := .tools/bin
TPY := .tools/venv/bin
# The pinned toolchain's own folder first on PATH, so cargo, rustc, clippy and
# rustfmt all come from it (a Homebrew Rust on PATH has no Windows std).
TOOLCHAIN_BIN = $(dir $(shell rustup which --toolchain $(RUST_TOOLCHAIN) cargo))
CARGO = PATH="$(TOOLCHAIN_BIN):$$PATH" cargo
# Coverage floor on the Linux CI runner. Raise it when coverage goes up, never lower it.
COV_FLOOR := 70
ifeq ($(shell uname -s),Linux)
COV_FAIL_UNDER := $(COV_FLOOR)
else
COV_FAIL_UNDER := 0
endif
# Own temp folder: the shared system one is cleaned up by other pytest runs on
# the same machine, which fails tests at setup.
PYTEST_ARGS := -p no:cacheprovider --basetemp .scratch/pytest-tmp
# These scans only use the standard library. Prefer an existing project
# interpreter, or the Python 3.11+ selected by the standalone CI job.
GATE_PY = $(firstword $(wildcard $(PY)) $(wildcard $(TPY)/python) python3)
LEAK_SCAN = $(GATE_PY) scripts/ci/gate.py leaks

.PHONY: ci tools fmt ci-lint ci-style ci-types ci-schema ci-python ci-rust ci-security ci-secrets ci-deps ci-workflows ci-leaks ci-conflicts

ci: ci-lint ci-schema ci-python ci-rust ci-security
	@echo "make ci: PASS"

CI_TOOLS := tools-python tools-gitleaks tools-actionlint tools-cargo-deny
.PHONY: $(CI_TOOLS)
tools: $(CI_TOOLS)

$(CI_TOOLS):
	@scripts/ci/tools.sh $(@:tools-%=%)

fmt: tools-python
	$(TPY)/ruff check --fix .
	$(TPY)/ruff format .
	$(CARGO) fmt --manifest-path $(CLIENTS) --all

# Lint: ruff (rules in pyproject.toml), ruff format, cargo fmt; mypy reports only.
ci-lint: ci-style ci-types

ci-style: tools-python venv
	$(TPY)/ruff check .
	$(TPY)/ruff format --check .
	$(CARGO) fmt --manifest-path $(CLIENTS) --all --check

ci-types: tools-python venv
	@n=$$($(TPY)/mypy --python-executable $(PY) 2>&1 | grep -c ': error:' || true); \
		echo "mypy (report only, not a gate yet): $$n error(s) in src/"

# The protocol schema is valid JSON Schema and every example in it validates,
# and the brain's frames match it (tests/test_protocol_spec.py).
ci-schema: venv
	@mkdir -p .scratch  # --basetemp's parent: a fresh checkout has no .scratch yet
	$(PY) -m pytest $(PYTEST_ARGS) tests/test_protocol_spec.py

ci-python: venv
	@mkdir -p .scratch/coverage  # also --basetemp's parent (.scratch)
	$(PY) -m coverage run -m pytest $(PYTEST_ARGS)
	@echo "line coverage (%), floor $(COV_FAIL_UNDER):"
	$(PY) -m coverage report --format=total --fail-under=$(COV_FAIL_UNDER)

# Clippy with warnings as errors (also for the Windows backends from macOS and
# Linux), then every client test, end to end against the real brain.
ci-rust: venv
	$(CARGO) clippy --locked --manifest-path $(CLIENTS) --workspace --all-targets -- -D warnings
	@if ! rustup target list --toolchain $(RUST_TOOLCHAIN) --installed | grep -qx $(WINDOWS_TARGET); then \
		echo "missing: rustup target add $(WINDOWS_TARGET) --toolchain $(RUST_TOOLCHAIN)"; exit 1; fi
	$(CARGO) clippy --locked --manifest-path $(CLIENTS) --workspace --all-targets --target $(WINDOWS_TARGET) -- -D warnings
	WINDOLIVE_PYTHON=$(abspath $(PY)) $(CARGO) test --locked --manifest-path $(CLIENTS)
	# The deny patterns' timing guard (debug builds skip it).
	$(CARGO) test --locked --release --manifest-path $(CLIENTS) -p windolive-gate --test backtracking

ci-security: ci-secrets ci-deps ci-workflows ci-leaks ci-conflicts

# Secrets anywhere in the git history (.gitleaksignore lists the reviewed false positives).
ci-secrets: tools-gitleaks
	$(TOOLS_BIN)/gitleaks detect --source . --no-banner --redact --exit-code 1

# Known vulnerabilities: every exact Python pin (pyproject.toml, all platforms
# and extras), the DMG's hashed brain lock, the CI tools' lock; then RustSec
# advisories, licenses and sources (crates.io only) with cargo-deny.
#
# CVE-2026-137940: Pillow crashes when ImageMath divides or takes a modulo by -1.
# Nothing here uses ImageMath, and no fixed Pillow exists yet (13.0.0 is the
# newest). Remove this when Pillow ships a fix.
AUDIT_IGNORE := --ignore-vuln CVE-2026-137940
ci-deps: tools-python tools-cargo-deny
	$(TPY)/python scripts/ci/gate.py pins --out .scratch/ci/pins.txt
	$(TPY)/pip-audit --strict --progress-spinner off $(AUDIT_IGNORE) --no-deps --disable-pip -r .scratch/ci/pins.txt
	@if [ -f scripts/brain-lock.txt ]; then \
		$(TPY)/pip-audit --strict --progress-spinner off $(AUDIT_IGNORE) --require-hashes --disable-pip -r scripts/brain-lock.txt; fi
	$(TPY)/pip-audit --strict --progress-spinner off --require-hashes --disable-pip -r scripts/ci/requirements-tools.txt
	PATH="$(TOOLCHAIN_BIN):$$PATH" $(TOOLS_BIN)/cargo-deny --manifest-path $(CLIENTS) --locked check

# Workflows: actionlint, zizmor, and our policy (no pull_request_target,
# actions pinned by commit, read-only token by default, a timeout on every
# job, no continue-on-error).
ci-workflows: tools-python tools-actionlint
	@sh scripts/ci/test_tools.sh
	$(TOOLS_BIN)/actionlint
	$(TPY)/zizmor --no-progress --min-severity low .github
	$(TPY)/python scripts/ci/gate.py workflows

ci-leaks:
	$(LEAK_SCAN)

# Merge conflict markers in any tracked text file, docs/ included (stdlib only).
ci-conflicts:
	$(GATE_PY) scripts/ci/gate.py conflicts

# End of speech to feedback, first action and first written answer, offline:
# fake model, fixture audio, a simulated FixtureApp, fixed seed.
# ARGS="--runs 5 --scenario search" for a quick look, ARGS="--replay" for the endpoint only.
.PHONY: bench-speed
bench-speed: venv
	$(PY) scripts/bench_speed.py $(ARGS)

# BENCHMARKS.md, rendered from the raw runs in benchmarks/ (never edit it by hand).
.PHONY: bench-report
bench-report: venv
	$(PY) scripts/bench_report.py

