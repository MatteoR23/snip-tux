#!/usr/bin/env python3
"""Unit tests for tools/release.py using temporary git repositories."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TOOL = ROOT / "tools/release.py"

FILES = {
    "Cargo.toml": '[package]\nname = "snip-tux"\nversion = "0.4.3"\n',
    "Cargo.lock": (
        '[[package]]\n'
        'name = "other"\n'
        'version = "9.9.9"\n'
        '\n'
        '[[package]]\n'
        'name = "snip-tux"\n'
        'version = "0.4.3"\n'
    ),
    "data/io.github.MatteoR23.snip_tux.metainfo.xml": (
        "<component>\n"
        "  <releases>\n"
        '    <release version="0.4.3" date="2026-12-29" type="development">\n'
        "      <description><p>Old</p></description>\n"
        "    </release>\n"
        "  </releases>\n"
        "</component>\n"
    ),
    "data/snip-tux.1": '.TH SNIP-TUX 1 "2026-12-29" "snip-tux 0.4.3" "User Commands"\n',
    "README.md": "tar xf snip-tux-0.4.3-linux-x86_64.tar.gz\n",
    "docs/install.md": "sudo apt install ./snip-tux_0.4.3-1_amd64.deb\n",
    "docs/faq.md": "## Is 0.4.3 stable?\n",
    "docs/platform-support.md": "| GNOME Wayland | 0.4.3 beta* |\n",
    "docs/index.html": "cd snip-tux-0.4.3-linux-x86_64\n",
    "docs/launch/press-kit.md": "| Version | 0.4.3 public beta |\n",
    "docs/launch/copy.md": "> 0.4.3 is a public beta.\n",
    "docs/apt-repository.md": "pool/main/s/snip-tux/snip-tux_0.4.3-1_amd64.deb\n",
    "packaging/arch/PKGBUILD": (
        "pkgname=snip-tux\n"
        "pkgver=0.4.3\n"
        "pkgrel=1\n"
        "source=(\"$pkgname-$pkgver.tar.gz::$url/archive/refs/tags/v$pkgver.tar.gz\")\n"
        "sha256sums=('" + "0" * 64 + "')\n"
    ),
    "packaging/flatpak/io.github.MatteoR23.snip_tux.json": json.dumps(
        {
            "modules": [
                {
                    "name": "snip-tux",
                    "sources": [
                        {
                            "type": "git",
                            "url": "https://github.com/MatteoR23/snip-tux.git",
                            "tag": "v0.4.3",
                            "commit": "0" * 40,
                        }
                    ],
                }
            ]
        },
        indent=4,
    )
    + "\n",
}


def git(repo, *args):
    subprocess.run(
        ["git", *args],
        cwd=repo,
        check=True,
        text=True,
        capture_output=True,
    )


def make_repo(commits, tag="v0.4.3"):
    tmp = tempfile.TemporaryDirectory()
    repo = Path(tmp.name)
    for rel, content in FILES.items():
        path = repo / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)
    git(repo, "init", "-q")
    git(repo, "config", "user.email", "test@example.com")
    git(repo, "config", "user.name", "Test")
    git(repo, "add", ".")
    git(repo, "commit", "-q", "-m", "chore: initial")
    git(repo, "tag", tag)
    for subject in commits:
        marker = repo / "change.txt"
        marker.write_text((marker.read_text() if marker.exists() else "") + subject + "\n")
        git(repo, "add", "change.txt")
        git(repo, "commit", "-q", "-m", subject)
    return tmp, repo


def run_tool(repo, *args):
    return subprocess.run(
        [sys.executable, str(TOOL), "--root", str(repo), *args],
        text=True,
        capture_output=True,
        check=False,
    )


class ReleaseToolTest(unittest.TestCase):
    def test_notes_group_visible_and_escape_xml_in_prepare(self):
        tmp, repo = make_repo(
            [
                "feat(editor): add <shapes> & arrows",
                "fix(capture): close the shm buffer",
                "perf(render): skip duplicate frames",
                "docs: internal plan note",
                "chore(ci): internal workflow note",
                "feat(api)!: drop the old flag",
            ]
        )
        self.addCleanup(tmp.cleanup)

        result = run_tool(repo, "notes", "--version", "0.4.4", "--from", "v0.4.3", "--date", "2026-12-30")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("### Features", result.stdout)
        self.assertIn("### Fixes", result.stdout)
        self.assertIn("### Breaking changes", result.stdout)
        self.assertIn("add <shapes> & arrows", result.stdout)
        self.assertIn("drop the old flag", result.stdout)
        self.assertNotIn("internal plan note", result.stdout)
        self.assertNotIn("internal workflow note", result.stdout)
        self.assertIn("compare/v0.4.3...v0.4.4", result.stdout)
        self.assertIn("### Fedora 42+ (.rpm)", result.stdout)

        result = run_tool(repo, "prepare", "--version", "0.4.4", "--from", "v0.4.3", "--date", "2026-12-30")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('version = "0.4.4"', (repo / "Cargo.toml").read_text())
        lock = (repo / "Cargo.lock").read_text()
        self.assertIn('name = "snip-tux"\nversion = "0.4.4"', lock)
        self.assertIn('name = "other"\nversion = "9.9.9"', lock)
        metainfo = (repo / "data/io.github.MatteoR23.snip_tux.metainfo.xml").read_text()
        self.assertIn('<release version="0.4.4" date="2026-12-30"', metainfo)
        self.assertIn("add &lt;shapes&gt; &amp; arrows", metainfo)
        self.assertIn('<release version="0.4.3"', metainfo)
        self.assertIn('"snip-tux 0.4.4"', (repo / "data/snip-tux.1").read_text())
        self.assertIn("snip-tux-0.4.4-linux-x86_64", (repo / "README.md").read_text())
        self.assertIn("## Is 0.4.4 stable?", (repo / "docs/faq.md").read_text())
        self.assertIn("0.4.4 beta*", (repo / "docs/platform-support.md").read_text())
        self.assertIn("0.4.4 public beta", (repo / "docs/launch/press-kit.md").read_text())
        self.assertTrue((repo / "docs/releases/0.4.4.md").exists())
        self.assertIn("drop the old flag", (repo / "docs/releases/0.4.4.md").read_text())

        # A second prepare for the same version is rejected.
        result = run_tool(repo, "prepare", "--version", "0.4.4", "--from", "v0.4.3")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("already in Cargo.toml", result.stderr)

    def test_prepare_rejects_existing_tag_and_empty_or_malformed_commits(self):
        tmp, repo = make_repo([])
        self.addCleanup(tmp.cleanup)
        result = run_tool(repo, "prepare", "--version", "0.4.3", "--from", "v0.4.3")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("tag v0.4.3 already exists", result.stderr)

        tmp2, repo2 = make_repo(["docs: only documentation"])
        self.addCleanup(tmp2.cleanup)
        result = run_tool(repo2, "prepare", "--version", "0.4.4", "--from", "v0.4.3")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("no user-visible commits", result.stderr)

        tmp3, repo3 = make_repo(["not a conventional subject"])
        self.addCleanup(tmp3.cleanup)
        result = run_tool(repo3, "notes", "--version", "0.4.4", "--from", "v0.4.3")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("not a Conventional Commit", result.stderr)

    def test_bump_and_pin(self):
        tmp, repo = make_repo(["fix: something"])
        self.addCleanup(tmp.cleanup)
        self.assertEqual(run_tool(repo, "bump", "--bump", "patch").stdout.strip(), "0.4.4")
        self.assertEqual(run_tool(repo, "bump", "--bump", "minor").stdout.strip(), "0.5.0")
        self.assertEqual(run_tool(repo, "bump", "--bump", "major").stdout.strip(), "1.0.0")

        archive = repo / "archive.tar.gz"
        archive.write_bytes(b"release source archive")
        import hashlib

        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        commit = "a" * 40
        result = run_tool(
            repo,
            "pin",
            "--tag",
            "v0.4.4",
            "--commit",
            commit,
            "--archive",
            str(archive),
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        pkgbuild = (repo / "packaging/arch/PKGBUILD").read_text()
        self.assertIn("pkgver=0.4.4", pkgbuild)
        self.assertIn(f"sha256sums=('{digest}')", pkgbuild)
        manifest = json.loads(
            (repo / "packaging/flatpak/io.github.MatteoR23.snip_tux.json").read_text()
        )
        source = manifest["modules"][0]["sources"][0]
        self.assertEqual(source["tag"], "v0.4.4")
        self.assertEqual(source["commit"], commit)


if __name__ == "__main__":
    unittest.main()
