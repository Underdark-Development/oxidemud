"""Exercise Docker installer staging without requiring root or a Docker daemon."""

import getpass
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile


repo = Path(__file__).resolve().parents[2]
source = (repo / "scripts/install.sh").read_text()
root_check = 'if [ "$EUID" -eq 0 ]; then'
assert root_check in source
source = source.replace(
    root_check,
    'if [ "$EUID" -eq 0 ] || [ "${OXIDE_TEST_ROOT:-}" = 1 ]; then',
    1,
)

with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    package = root / "package"
    (package / "bin").mkdir(parents=True)
    (package / "content" / "new" / "nested").mkdir(parents=True)
    (package / ".version").write_text("2.0\n")
    (package / "install.sh").write_text(source)
    (package / "bin" / "oxide-server").write_text("server")
    (package / "bin" / "oxide-mcp").write_text("mcp")
    (package / "content" / "old.toml").write_text("new")
    (package / "content" / "new" / "nested" / "file.toml").write_text("added")
    (package / "server.toml").write_text("server")

    mockbin = root / "mockbin"
    mockbin.mkdir()
    (mockbin / "stat").write_text(
        '#!/bin/sh\ncase "$3" in */content) echo 2345:2345;; '
        '*/data|*/backups) echo 3456:3456;; *) exit 1;; esac\n'
    )
    (mockbin / "chown").write_text(
        '#!/bin/sh\nprintf "%s\\n" "$*" >> "$CHOWN_LOG"\n'
    )
    for path in mockbin.iterdir():
        path.chmod(0o755)
    env = os.environ.copy()
    env.update(
        PATH=f"{mockbin}:{env['PATH']}",
        OXIDE_TEST_ROOT="1",
        SUDO_UID=str(os.getuid()),
        SUDO_GID=str(os.getgid()),
        SUDO_USER=getpass.getuser(),
        CHOWN_LOG=str(root / "chown.log"),
    )

    def run(target, *flags):
        subprocess.run(
            [
                "bash", "install.sh", "-y", "--install-dir", str(target),
                "--docker", "--no-spade", "--no-symlinks", "--non-interactive", *flags,
            ],
            cwd=package, env=env, check=True, stdout=subprocess.DEVNULL,
        )

    fresh = root / "fresh"
    run(fresh)
    assert (fresh / "content/old.toml").read_text() == "new"

    for mode in ("overwrite", "merge", "preserve"):
        target = root / mode
        (target / "content").mkdir(parents=True)
        (target / "content/old.toml").write_text("old")
        (target / "data/backups").mkdir(parents=True)
        with sqlite3.connect(target / "data/mud.db") as db:
            db.execute("create table marker (value text)")
            db.execute("insert into marker values ('original')")
        (root / "chown.log").write_text("")
        run(target, *([] if mode == "preserve" else ["--" + mode]))
        log = (root / "chown.log").read_text()
        backups = list((target / "data/backups").glob("mud.db.pre-upgrade-*"))
        assert len(backups) == 1
        with sqlite3.connect(backups[0]) as db:
            assert db.execute("select value from marker").fetchone() == ("original",)
        assert backups[0].stat().st_mode & 0o777 == 0o600
        assert (target / "data/backups").stat().st_mode & 0o777 == 0o700
        assert f"3456:3456 {backups[0]}" in log
        assert (target / "content/old.toml").read_text() == ("new" if mode == "overwrite" else "old")
        assert (target / "content/new/nested/file.toml").exists() == (mode != "preserve")
        if mode == "merge":
            for path in ("new", "new/nested", "new/nested/file.toml"):
                assert f"2345:2345 {target / 'content' / path}" in log
        if mode == "overwrite":
            assert f"-R 2345:2345 {target / 'content'}" in log
            old = list((target / "data/backups").glob("content.pre-upgrade-*"))
            assert len(old) == 1 and (old[0] / "old.toml").read_text() == "old"
        assert not any("-R" in line and f"{target}/data" in line for line in log.splitlines())

    no_database = root / "no-database"
    (no_database / "content").mkdir(parents=True)
    (no_database / "content/old.toml").write_text("old")
    (no_database / "data").mkdir()
    (root / "chown.log").write_text("")
    run(no_database, "--overwrite")
    assert f"3456:3456 {no_database / 'data/backups'}" in (root / "chown.log").read_text()
    assert (no_database / "data/backups").stat().st_mode & 0o777 == 0o700
    print("Docker installer simulation: fresh, overwrite, merge, preserve passed")
