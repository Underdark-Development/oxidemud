"""Check the unattended Docker deployment command without a Docker daemon."""

import os
from pathlib import Path
import subprocess
import tarfile
import tempfile


repo = Path(__file__).resolve().parents[2]
workflow = (repo / ".github/workflows/deploy.yml").read_text()
remote = workflow.split("cat > /tmp/oxide-deploy-remote.sh <<'REMOTE'\n", 1)[1]
remote = remote.split("\n          REMOTE", 1)[0]
remote = "\n".join(line[10:] for line in remote.splitlines()) + "\n"
remote = remote.replace("cd /tmp", 'cd "$TEST_TMP"')

with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    package = root / "package"
    package.mkdir()
    (package / "install.sh").write_text("#!/bin/sh\n")
    archive = root / "release.tar.gz"
    with tarfile.open(archive, "w:gz") as tar:
        tar.add(package, arcname="release")
    mockbin = root / "bin"
    mockbin.mkdir()
    docker = mockbin / "docker"
    docker.write_text(
        '#!/bin/sh\nprintf "%s\\n" "$*" >> "$DOCKER_LOG"\n'
        'if [ "$1" = build ]; then cat > "$DOCKERFILE_LOG"; fi\n'
    )
    docker.chmod(0o755)
    install = root / "install"
    script = remote
    for placeholder, value in {
        "__INSTALL_DIR__": str(install),
        "__DEPLOY_MODE__": "docker",
        "__RUN_AS_USER__": "oxide",
        "__CONTENT_FLAG__": "--overwrite",
        "__ARCHIVE__": archive.name,
        "__TUNNEL_TOKEN_B64__": "",
    }.items():
        script = script.replace(placeholder, value)
    env = os.environ.copy()
    env.update(
        PATH=f"{mockbin}:{env['PATH']}",
        TEST_TMP=str(root),
        DOCKER_LOG=str(root / "docker.log"),
        DOCKERFILE_LOG=str(root / "Dockerfile"),
    )
    subprocess.run(["bash", "-n"], input=script, text=True, check=True)
    subprocess.run(["bash"], input=script, text=True, env=env, check=True)
    calls = (root / "docker.log").read_text().splitlines()
    assert len(calls) == 2
    assert calls[0] == "build -t oxide-deploy-installer -"
    assert "sqlite3" in (root / "Dockerfile").read_text()
    assert calls[1].startswith("run --rm --network none --read-only ")
    assert f"source={install.resolve()},target=/app" in calls[1]
    assert f"SUDO_UID={os.getuid()}" in calls[1]
    assert f"SUDO_GID={os.getgid()}" in calls[1]
    assert "./install.sh -y --install-dir /app --docker" in calls[1]
    assert calls[1].endswith("--overwrite")
    assert install.is_dir()
    print("Docker deployment command simulation passed")
