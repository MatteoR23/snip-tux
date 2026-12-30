#!/usr/bin/env python3
"""Prepare and publish Snip Tux releases from Conventional Commits.

Subcommands:
  bump --bump patch|minor|major
  notes --version X [--from REF] [--to REF] [--date YYYY-MM-DD]
  prepare --version X [--from REF] [--to REF] [--date YYYY-MM-DD]
  pin --tag vX --commit SHA --archive PATH

The script only uses the Python standard library and is run on the GitHub
Actions runner. It never calls the network.
"""

import argparse
import datetime as dt
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path
from xml.sax.saxutils import escape as xml_escape

REPO = "MatteoR23/snip-tux"
REMOTE_URL = f"https://github.com/{REPO}"

VISIBLE = {
    "feat": "Features",
    "fix": "Fixes",
    "perf": "Performance",
    "revert": "Reverts",
}
GROUP_ORDER = ["Features", "Fixes", "Performance", "Reverts", "Breaking changes"]

# Files whose examples name the current release and are rewritten mechanically.
VERSIONED_DOCS = [
    "README.md",
    "docs/install.md",
    "docs/faq.md",
    "docs/platform-support.md",
    "docs/index.html",
    "docs/launch/press-kit.md",
    "docs/launch/copy.md",
    "docs/apt-repository.md",
]

HEADER_RE = re.compile(
    r"^(?P<type>[A-Za-z][A-Za-z0-9-]*)(?:\((?P<scope>[^)]+)\))?"
    r"(?P<bang>!)?: (?P<desc>.+)$"
)
BREAKING_RE = re.compile(r"(?mi)^BREAKING[ -]CHANGE:\s*(.+)$")
SEMVER_RE = re.compile(r"^\d+\.\d+\.\d+$")


class ReleaseError(Exception):
    pass


def git(root, *args, check=True):
    result = subprocess.run(
        ["git", *args],
        cwd=root,
        text=True,
        capture_output=True,
        check=False,
    )
    if check and result.returncode != 0:
        message = result.stderr.strip() or result.stdout.strip()
        raise ReleaseError(f"git {' '.join(args)} failed: {message}")
    return result


def latest_tag(root):
    result = git(root, "describe", "--tags", "--abbrev=0", "--match", "v[0-9]*", check=False)
    if result.returncode != 0:
        raise ReleaseError("no version tag found (expected a tag like v0.4.3)")
    return result.stdout.strip()


def parse_semver(value):
    if not SEMVER_RE.match(value):
        raise ReleaseError(f"invalid version {value!r}: expected MAJOR.MINOR.PATCH")
    return tuple(int(part) for part in value.split("."))


def cargo_version(root):
    text = (Path(root) / "Cargo.toml").read_text()
    match = re.search(r'(?m)^version = "([^"]+)"', text)
    if not match:
        raise ReleaseError("Cargo.toml has no package version")
    return match.group(1)


def bump_version(current, kind):
    major, minor, patch = parse_semver(current)
    if kind == "major":
        return f"{major + 1}.0.0"
    if kind == "minor":
        return f"{major}.{minor + 1}.0"
    if kind == "patch":
        return f"{major}.{minor}.{patch + 1}"
    raise ReleaseError(f"unknown bump {kind!r}")


def tag_exists(root, tag):
    return git(root, "rev-parse", "-q", "--verify", f"refs/tags/{tag}", check=False).returncode == 0


def parse_commits(root, from_ref, to_ref):
    fmt = "%H%x00%B%x1e"
    result = git(root, "log", "--no-merges", f"--format={fmt}", f"{from_ref}..{to_ref}")
    groups = {name: [] for name in GROUP_ORDER}
    for record in result.stdout.split("\x1e"):
        record = record.strip("\n")
        if not record:
            continue
        sha, _, message = record.partition("\x00")
        lines = message.strip().splitlines()
        if not lines:
            continue
        subject = lines[0]
        body = "\n".join(lines[1:])
        match = HEADER_RE.match(subject)
        if not match:
            raise ReleaseError(
                f"commit {sha[:8]} is not a Conventional Commit: {subject!r}"
            )
        kind = match.group("type").lower()
        scope = match.group("scope")
        desc = match.group("desc").strip()
        breaking = bool(match.group("bang")) or bool(BREAKING_RE.search(body))
        entry = {
            "sha": sha,
            "short": sha[:7],
            "type": kind,
            "scope": scope,
            "desc": desc,
            "breaking": breaking,
        }
        if breaking:
            groups["Breaking changes"].append(entry)
        elif kind in VISIBLE:
            groups[VISIBLE[kind]].append(entry)
    return groups


def has_notes(groups):
    return any(groups.values())


def bullet_markdown(entry):
    prefix = f"**{entry['scope']}:** " if entry["scope"] else ""
    return (
        f"- {prefix}{entry['desc']} "
        f"([{entry['short']}]({REMOTE_URL}/commit/{entry['sha']}))"
    )


def notes_markdown(version, groups, from_ref, date):
    lines = [f"# Snip Tux {version}", "", "## What changed", ""]
    for name in GROUP_ORDER:
        entries = groups[name]
        if not entries:
            continue
        lines.append(f"### {name}")
        lines.append("")
        for entry in entries:
            text = bullet_markdown(entry)
            if name == "Breaking changes":
                text = f"- **Breaking:** {entry['desc']} ([{entry['short']}]({REMOTE_URL}/commit/{entry['sha']}))"
            lines.append(text)
        lines.append("")
    compare = f"{REMOTE_URL}/compare/{from_ref}...v{version}"
    lines.extend(
        [
            "## Full changelog",
            "",
            compare,
            "",
            f"Released on {date}.",
            "",
            "## Install",
            "",
            "### Debian 13 APT repository",
            "",
            "```bash",
            "sudo install -d -m 0755 /etc/apt/keyrings",
            "curl -fsSL https://matteor23.github.io/snip-tux/apt/snip-tux-archive-keyring.gpg \\",
            "  | sudo tee /etc/apt/keyrings/snip-tux.gpg >/dev/null",
            'echo "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/snip-tux.gpg] https://matteor23.github.io/snip-tux/apt trixie main" \\',
            "  | sudo tee /etc/apt/sources.list.d/snip-tux.list",
            "sudo apt update",
            "sudo apt install snip-tux",
            "snip-tux --doctor",
            "```",
            "",
            "Verify the key fingerprint",
            "`DF7D A55F 2F04 0560 C70A  7C77 DEAB CE5A F64F 2B04` before trusting the",
            "repository.",
            "",
            "### Direct .deb",
            "",
            "```bash",
            f"sudo apt install ./snip-tux_{version}-1_amd64.deb",
            "snip-tux --doctor",
            "```",
            "",
            "### Tarball",
            "",
            "```bash",
            f"tar xf snip-tux-{version}-linux-x86_64.tar.gz",
            f"cd snip-tux-{version}-linux-x86_64",
            "sudo ./install.sh              # or: PREFIX=$HOME/.local ./install.sh",
            "```",
            "",
            "### Fedora 42+ (.rpm)",
            "",
            "```bash",
            f"sudo dnf install ./snip-tux-{version}-1.x86_64.rpm",
            "snip-tux --doctor",
            "```",
            "",
            "### Flathub",
            "",
            "The Flathub package is in progress. When it is accepted:",
            "",
            "```bash",
            "flatpak install flathub io.github.MatteoR23.snip_tux",
            "```",
            "",
            "## Verifying the download",
            "",
            "```bash",
            "sha256sum -c SHA256SUMS --ignore-missing",
            "```",
            "",
            "## Feedback",
            "",
            f"Open an issue at <{REMOTE_URL}/issues> with the output",
            "of `snip-tux --doctor`, your distribution, desktop and session type.",
            "",
            "## Licensing",
            "",
            "Snip Tux is licensed under GPL-3.0-or-later. The packages include",
            "`THIRD-PARTY-LICENSES.md` with the notices of the Rust crates and the licenses",
            "of the dynamically linked system libraries.",
            "",
        ]
    )
    return "\n".join(lines)


def metainfo_block(version, date, groups):
    items = []
    for name in GROUP_ORDER:
        for entry in groups[name]:
            text = entry["desc"]
            if name == "Breaking changes":
                text = f"Breaking change: {text}"
            elif entry["scope"]:
                text = f"{entry['scope']}: {text}"
            items.append(text)
    bullet_lines = "\n".join(f"          <li>{xml_escape(item)}</li>" for item in items)
    return (
        f'    <release version="{version}" date="{date}" type="development">\n'
        "      <description>\n"
        "        <ul>\n"
        f"{bullet_lines}\n"
        "        </ul>\n"
        "      </description>\n"
        "    </release>\n"
    )


def update_docs_version(text, old, new):
    return text.replace(old, new)


def prepare(root, version, from_ref=None, to_ref="HEAD", date=None):
    root = Path(root)
    parse_semver(version)
    if tag_exists(root, f"v{version}"):
        raise ReleaseError(f"tag v{version} already exists")

    old = cargo_version(root)
    if old == version:
        raise ReleaseError(f"version {version} is already in Cargo.toml")

    if from_ref is None:
        from_ref = latest_tag(root)
    date = date or dt.date.today().isoformat()
    groups = parse_commits(root, from_ref, to_ref)
    if not has_notes(groups):
        raise ReleaseError(
            f"no user-visible commits between {from_ref} and {to_ref}; "
            "use feat, fix, perf, revert or a breaking change"
        )

    files = {}
    cargo = (root / "Cargo.toml").read_text()
    files["Cargo.toml"] = re.sub(
        r'(?m)^version = "[^"]+"', f'version = "{version}"', cargo, count=1
    )
    lock = (root / "Cargo.lock").read_text()
    lock_new, count = re.subn(
        r'(?m)(\[\[package\]\]\nname = "snip-tux"\nversion = ")[^"]+(")',
        rf"\g<1>{version}\g<2>",
        lock,
        count=1,
    )
    if count != 1:
        raise ReleaseError('Cargo.lock has no snip-tux package block')
    files["Cargo.lock"] = lock_new

    metainfo_path = root / "data/io.github.MatteoR23.snip_tux.metainfo.xml"
    metainfo = metainfo_path.read_text()
    marker = "<releases>\n"
    if marker not in metainfo:
        raise ReleaseError("metainfo has no <releases> block")
    files[str(metainfo_path.relative_to(root))] = metainfo.replace(
        marker, marker + metainfo_block(version, date, groups), 1
    )

    man_path = root / "data/snip-tux.1"
    man = man_path.read_text()
    man_new, count = re.subn(
        r'^\.TH SNIP-TUX 1 "[^"]*" "snip-tux [^"]*" "User Commands"$',
        f'.TH SNIP-TUX 1 "{date}" "snip-tux {version}" "User Commands"',
        man,
        count=1,
        flags=re.M,
    )
    if count != 1:
        raise ReleaseError("man page header not found")
    files[str(man_path.relative_to(root))] = man_new

    for rel in VERSIONED_DOCS:
        path = root / rel
        if not path.exists():
            continue
        files[rel] = update_docs_version(path.read_text(), old, version)

    notes_rel = f"docs/releases/{version}.md"
    notes_path = root / notes_rel
    if notes_path.exists():
        raise ReleaseError(f"{notes_rel} already exists")
    files[notes_rel] = notes_markdown(version, groups, from_ref, date)

    for rel, content in files.items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)
    return sorted(files)


def parse_pkgbuild(text):
    version_match = re.search(r"(?m)^pkgver=([^\n]+)$", text)
    sum_match = re.search(r"(?m)^sha256sums=\('([0-9a-f]{64})'\)$", text)
    if not version_match or not sum_match:
        raise ReleaseError("PKGBUILD has no pkgver or sha256sums")
    return version_match, sum_match


def pin(root, tag, commit, archive_path):
    root = Path(root)
    if not re.fullmatch(r"v\d+\.\d+\.\d+", tag):
        raise ReleaseError(f"invalid tag {tag!r}")
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ReleaseError(f"invalid commit SHA {commit!r}")
    version = tag[1:]
    archive = Path(archive_path)
    if not archive.is_file():
        raise ReleaseError(f"archive not found: {archive}")
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()

    pkgbuild_path = root / "packaging/arch/PKGBUILD"
    pkgbuild = pkgbuild_path.read_text()
    version_match, sum_match = parse_pkgbuild(pkgbuild)
    pkgbuild = (
        pkgbuild[: version_match.start(1)]
        + version
        + pkgbuild[version_match.end(1) :]
    )
    # Re-find after the first replacement because offsets may differ.
    version_match, sum_match = parse_pkgbuild(pkgbuild)
    pkgbuild = (
        pkgbuild[: sum_match.start(1)]
        + digest
        + pkgbuild[sum_match.end(1) :]
    )

    manifest_path = root / "packaging/flatpak/io.github.MatteoR23.snip_tux.json"
    manifest = manifest_path.read_text()
    tag_new, count = re.subn(
        r'("url": "https://github\.com/MatteoR23/snip-tux\.git",\n'
        r'\s*"tag": ")[^"]+(",\n\s*"commit": ")[^"]+(")',
        rf"\g<1>{tag}\g<2>{commit}\g<3>",
        manifest,
        count=1,
    )
    if count != 1:
        raise ReleaseError("Flatpak manifest snip-tux git source not found")
    json.loads(tag_new)  # keep the manifest valid JSON

    pkgbuild_path.write_text(pkgbuild)
    manifest_path.write_text(tag_new)
    return digest, sorted([str(pkgbuild_path.relative_to(root)), str(manifest_path.relative_to(root))])


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", default=str(Path(__file__).resolve().parent.parent))
    sub = parser.add_subparsers(dest="command", required=True)

    p_bump = sub.add_parser("bump")
    p_bump.add_argument("--bump", choices=["patch", "minor", "major"], required=True)

    p_notes = sub.add_parser("notes")
    p_notes.add_argument("--version", required=True)
    p_notes.add_argument("--from", dest="from_ref", default=None)
    p_notes.add_argument("--to", dest="to_ref", default="HEAD")
    p_notes.add_argument("--date", default=None)

    p_prepare = sub.add_parser("prepare")
    p_prepare.add_argument("--version", required=True)
    p_prepare.add_argument("--from", dest="from_ref", default=None)
    p_prepare.add_argument("--to", dest="to_ref", default="HEAD")
    p_prepare.add_argument("--date", default=None)

    p_pin = sub.add_parser("pin")
    p_pin.add_argument("--tag", required=True)
    p_pin.add_argument("--commit", required=True)
    p_pin.add_argument("--archive", required=True)

    args = parser.parse_args(argv)
    root = Path(args.root)
    try:
        if args.command == "bump":
            current = latest_tag(root).lstrip("v")
            print(bump_version(current, args.bump))
        elif args.command == "notes":
            from_ref = args.from_ref or latest_tag(root)
            groups = parse_commits(root, from_ref, args.to_ref)
            if not has_notes(groups):
                raise ReleaseError("no user-visible commits in the range")
            date = args.date or dt.date.today().isoformat()
            sys.stdout.write(notes_markdown(args.version, groups, from_ref, date))
        elif args.command == "prepare":
            changed = prepare(root, args.version, args.from_ref, args.to_ref, args.date)
            print("updated: " + ", ".join(changed))
        elif args.command == "pin":
            digest, changed = pin(root, args.tag, args.commit, args.archive)
            print(digest)
            print("updated: " + ", ".join(changed))
    except ReleaseError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
