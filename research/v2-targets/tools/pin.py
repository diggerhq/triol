#!/usr/bin/env python3
"""Maintainer helper (network, needs `gh`): resolve seeds.json into pinned
corpus entries. Not part of the check; check.py only trusts corpus.json.

For each seed it records (from GitHub releases unless the seed gives a
vendor `url`) the release asset URL, size, GitHub's asset
digest, the tag's commit and the license file blob at that commit. The sha256
in corpus.json is always the one computed from the downloaded bytes
(acquire.py --pin), and must equal GitHub's digest when GitHub has one.
"""
import json
import subprocess
import sys


def gh(path):
    out = subprocess.run(["gh", "api", path], check=True, capture_output=True, text=True).stdout
    return json.loads(out)


def tag_commit(repo, tag):
    ref = gh(f"repos/{repo}/git/ref/tags/{tag}")
    obj = ref["object"]
    while obj["type"] == "tag":
        obj = gh(f"repos/{repo}/git/tags/{obj['sha']}")["object"]
    return obj["sha"]


def main(argv):
    seeds = json.load(open(argv[1]))
    out = []
    for s in seeds:
        e = dict(s)
        if "url" not in s:
            rel = gh(f"repos/{s['repo']}/releases/tags/{s['tag']}")
            a = [x for x in rel["assets"] if x["name"] == s["asset"]]
            if not a:
                sys.exit(f"{s['id']}: asset {s['asset']} not in {s['tag']}")
            a = a[0]
            e["url"] = a["browser_download_url"]
            e["size"] = a["size"]
            e["github_digest"] = a.get("digest")
        if True:
            e["commit"] = tag_commit(s["repo"], s["tag"])
            lic = gh(f"repos/{s['repo']}/contents/{s['license_file']}?ref={e['commit']}")
            e["license_blob"] = lic["sha"]
        out.append(e)
    json.dump(out, sys.stdout, indent=1)
    print()


if __name__ == "__main__":
    main(sys.argv)
