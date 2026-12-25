"""tools/hakfa/propose-dictionary.sh against a local remote and a stand-in `gh`.

Pushing the branch and opening the PR can fail apart from each other; a version must not get
stuck between the two, and a run that leaves no PR behind must not look like a success.
"""

from __future__ import annotations

import os
import subprocess
from pathlib import Path

import pytest

SCRIPT = Path(__file__).resolve().parents[2] / "tools/hakfa/propose-dictionary.sh"
BRANCH = "chore/hakspring-2027010101"

# PRs live in $GH_STATE/prs; `create` is refused while $GH_STATE/refuse exists. Issues are off, as in the repository.
GH = """#!/usr/bin/env bash
echo "$1 $2" >> "$GH_STATE/calls"
case "$1 $2" in
  "pr list") cat "$GH_STATE/prs" 2> /dev/null || true ;;
  "pr create")
    [ ! -e "$GH_STATE/refuse" ] || { echo "not permitted to create pull requests" >&2; exit 1; }
    echo https://example.test/pr/1 | tee -a "$GH_STATE/prs"
    while [ $# -gt 0 ]; do [ "$1" != --body-file ] || cp "$2" "$GH_STATE/body.md"; shift; done ;;
  *) echo "the repository has disabled issues" >&2; exit 1 ;;
esac
"""


def git(*args, cwd):
    return subprocess.run(["git", *args], cwd=cwd, check=True, capture_output=True, text=True).stdout


class Runner:
    def __init__(self, root: Path):
        self.root = root
        self.state = root / "gh"
        self.state.mkdir()
        self.bin = root / "bin"
        self.bin.mkdir()
        (self.bin / "gh").write_text(GH)
        (self.bin / "gh").chmod(0o755)
        self.origin = root / "origin.git"
        git("init", "-q", "--bare", "-b", "main", str(self.origin), cwd=root)
        seed = self.checkout("seed")
        (seed / "words.csv").write_text("old\n")
        git("add", ".", cwd=seed)
        git("-c", "user.name=t", "-c", "user.email=t@example.test", "commit", "-qm", "seed", cwd=seed)
        git("push", "-q", "origin", "HEAD:main", cwd=seed)
        (seed / "words.csv").write_text("new\n")
        self.patch = git("diff", "--binary", cwd=seed)
        self.runs = 0

    def checkout(self, name: str) -> Path:
        git("clone", "-q", str(self.origin), name, cwd=self.root)
        return self.root / name

    def run(self) -> subprocess.CompletedProcess:
        """One scheduled run: a fresh checkout of main and the rebuild job's files."""
        self.runs += 1
        out = self.root / f"out{self.runs}"
        out.mkdir()
        (out / "dictionary.patch").write_text(self.patch)
        (out / "rows.txt").write_text("1\t1\twords.csv\n")
        (out / "coverage.txt").write_text("coverage\n")
        self.summary = self.root / f"summary{self.runs}.md"
        self.summary.touch()
        env = {
            **os.environ,
            "PATH": f"{self.bin}{os.pathsep}{os.environ['PATH']}",
            "GH_STATE": str(self.state),
            "GITHUB_STEP_SUMMARY": str(self.summary),
            "GITHUB_SERVER_URL": "https://github.com",
            "GITHUB_REPOSITORY": "owner/kipan",
            "RUNNER_TEMP": str(self.root),
            "VERSION": "2027010101",
            "COMMIT": "abc123",
        }
        cwd = self.checkout(f"run{self.runs}")
        return subprocess.run(["bash", str(SCRIPT), str(out)], cwd=cwd, env=env, capture_output=True, text=True)

    def calls(self, name: str) -> int:
        return (self.state / "calls").read_text().splitlines().count(name)

    def pushed(self) -> str:
        return git("rev-parse", f"refs/heads/{BRANCH}", cwd=self.origin).strip()


@pytest.fixture
def runner(tmp_path):
    return Runner(tmp_path)


def test_first_run_pushes_the_branch_and_opens_the_pr(runner):
    done = runner.run()
    assert done.returncode == 0, done.stderr
    assert git("show", f"{BRANCH}:words.csv", cwd=runner.origin) == "new\n"
    assert "coverage" in (runner.state / "body.md").read_text()


def test_a_refused_pr_fails_the_run_and_leaves_a_link(runner):
    (runner.state / "refuse").touch()
    done = runner.run()
    assert done.returncode == 1
    link = f"https://github.com/owner/kipan/compare/main...{BRANCH}?expand=1"
    assert link in runner.summary.read_text()
    assert "::error" in done.stdout and link in done.stdout
    assert runner.calls("issue create") == 0


def test_a_pushed_branch_without_a_pr_gets_one_on_the_next_run(runner):
    (runner.state / "refuse").touch()
    runner.run()
    pushed = runner.pushed()
    (runner.state / "refuse").unlink()

    done = runner.run()

    assert done.returncode == 0, done.stderr
    assert (runner.state / "prs").read_text().strip() == "https://example.test/pr/1"
    assert runner.pushed() == pushed


def test_a_version_with_a_pr_is_left_alone(runner):
    runner.run()
    done = runner.run()
    assert done.returncode == 0
    assert runner.calls("pr create") == 1
    assert "https://example.test/pr/1" in runner.summary.read_text()
