"""将 GitHub 最新正式版的签名更新包和中文清单发布到 CNB 独立分支。"""
import base64
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
from urllib.request import urlopen

SOURCE = "https://github.com/laolaolulu/debug-comm/releases"
REPO = "https://cnb.cool/laolaolulu/debug-comm"
BRANCH = "cnb-updates"
RAW = f"{REPO}/-/git/raw/{BRANCH}"


def fetch(url):
    with urlopen(url, timeout=120) as response:
        return response.read()


def publish(folder):
    def git(*args, **options):
        return subprocess.check_output(["git", *args], cwd=folder, **options).strip()

    git("init", "-q", "-b", BRANCH)
    remote = REPO + ".git"
    if git("ls-remote", "--heads", remote, BRANCH):
        git("fetch", "--depth=1", remote, BRANCH)
        git("reset", "--hard", "FETCH_HEAD")
    manifest = json.loads(fetch(f"{SOURCE}/latest/download/latest.json"))
    version = manifest["version"]
    prefix = f"{SOURCE}/download/v{version}/"
    hashes = {}
    for item in manifest["platforms"].values():
        url = item["url"]
        name = url.removeprefix(prefix)
        if not url.startswith(prefix) or not name or not item["signature"] or any(
            ch not in "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._-" for ch in name
        ) or name.startswith("."):
            raise ValueError(f"无效的更新包地址或签名: {url}")
        if name not in hashes:
            payload = fetch(url)
            digest = hashlib.sha256(payload).hexdigest()
            path = f"{digest}/{name}"
            (folder / digest).mkdir(exist_ok=True)
            (folder / path).write_bytes(payload)
            hashes[name] = path
        item["url"] = f"{RAW}/{hashes[name]}"
    if not hashes:
        raise ValueError("更新清单为空")
    (folder / "latest.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf8")
    git("add", "--", "latest.json", *hashes.values())
    if git("diff", "--cached", "--name-only"):
        git("-c", "user.name=github-actions[bot]", "-c", "user.email=41898282+github-actions[bot]@users.noreply.github.com",
            "commit", "-m", f"Update {version}")
        auth = base64.b64encode(("cnb:" + os.environ["CNB_TOKEN"]).encode()).decode()
        env = dict(os.environ, GIT_CONFIG_COUNT="1", GIT_CONFIG_KEY_0="http.https://cnb.cool/.extraheader",
                   GIT_CONFIG_VALUE_0=f"Authorization: Basic {auth}")
        git("push", remote, f"HEAD:refs/heads/{BRANCH}", env=env)
    if json.loads(fetch(f"{RAW}/latest.json")) != manifest:
        raise ValueError("CNB 更新清单不一致")
    for path in hashes.values():
        if hashlib.sha256(fetch(f"{RAW}/{path}")).hexdigest() != path.split("/")[0]:
            raise ValueError(f"CNB 文件校验失败: {path}")
        print("Verified", path)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        publish(Path(tmp))
