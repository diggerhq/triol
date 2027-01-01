"""Render the engineering plan and the initial agent prompts from tracked sources."""
import argparse
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
import dispatch

GROUPS = {
    "A01": "First wave",
    "B01": "Kernel integration",
    "C01": "Dynamic runtime",
    "D01": "Third-party applications and product decision",
    "F01": "Features enabled by evidence",
    "P01": "CI pilot",
    "H01": "Desktop and hardware",
}


def section(name):
    source = (ROOT / name).read_text().strip()
    return re.sub(r'\[([^\]]+)\]\((?:docs/|planning/|COORDINATOR)[^)]+\)', r'\1', source)


def render(jobs):
    parts = [section("ROADMAP.md") + """

## Guide to this document

Start with Linux setup and the language decision. The coordinator brief, worker rules,
contracts, risk register, kernel and userspace notes, all work orders and sources follow.
Repository paths and commands refer to the checkout from Tirol.bundle or the source ZIP.
All gate and acceptance criteria below describe work to be demonstrated."""]
    for name in ("docs/linux.md", "docs/language.md", "COORDINATOR.md", "AGENTS.md",
                 "docs/contracts.md", "docs/risks.md", "docs/kernel.md", "docs/abi.md"):
        parts.append(section(name))
    tasks = ["# All work orders"]
    for key, job in jobs.items():
        if key in GROUPS:
            tasks.append("## " + GROUPS[key])
        needs = ", ".join(job["needs"]) or "No predecessors"
        tasks.append(f"### {key} · {job['title']}\n\n**Needs** {needs}\n\n"
                     f"**Owns** `{job['owns']}/`\n\n{job['work']}\n\n"
                     f"**Acceptance** — {job['accept']}")
    parts += ["\n\n".join(tasks), section("docs/sources.md")]
    return "\n\n---\n\n".join(parts) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    jobs = dispatch.validate(json.loads((ROOT / "planning/tasks.json").read_text()))
    prompts = ROOT / "first-wave"
    outputs = {ROOT / "PLAN.md": render(jobs)}
    outputs.update({prompts / f"{key}.md": dispatch.prompt(job, jobs)
                    for key, job in jobs.items() if not job["needs"]})
    obsolete = set(prompts.glob("*.md")) - set(outputs)
    if obsolete:
        sys.exit(f"Review obsolete first-wave prompts: {sorted(obsolete)}")
    for path, body in outputs.items():
        if args.check:
            if not path.exists() or path.read_text() != body:
                sys.exit(f"Run python3 tools/render_plan.py to update {path.name}")
        else:
            path.parent.mkdir(exist_ok=True)
            path.write_text(body)
    print(f"Plan covers {len(jobs)} jobs and {len(outputs)-1} initial prompts")


if __name__ == "__main__":
    main()
