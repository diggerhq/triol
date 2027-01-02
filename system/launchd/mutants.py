#!/usr/bin/env python3
"""Negative controls: plant one bug at a time in a temporary copy of the crate and
require the tests to fail.

Run: python3 -I system/launchd/mutants.py   (exit 1 if any mutant survives)
"""
import os, shutil, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))

L, C, J, X = "src/launchd.rs", "src/launchctl.rs", "src/job.rs", "src/plist.rs"
MUTANTS = [
    ("check-in by any process", L, "        if caller != Some(svc.job) {", "        if false {"),
    ("second check-in allowed", L, "        if svc.active {\n            return (BOOTSTRAP_SERVICE_ACTIVE", "        if false {\n            return (BOOTSTRAP_SERVICE_ACTIVE"),
    ("HideUntilCheckIn ignored", L, "(svc.job, svc.hide && !svc.active)", "(svc.job, false)"),
    ("disabled service still found", L, "if hidden || self.disabled(r.job.domain, &r.job.label.clone()) {", "if hidden {"),
    ("gui skips user domain", L, "Domain::Gui(u) => Some(Domain::User(u)),", "Domain::Gui(_) => Some(Domain::System),"),
    ("check-in searches parent domains", L, "let Some(s) = self.find_svc(domain, name) else {", "let Some(s) = self.chain(domain).iter().find_map(|d| self.find_svc(*d, name)) else {"),
    ("look-up ignores the caller's pid domain", L, "            if self.has_domain(Domain::Pid(p)) {", "            if false {"),
    ("launch without demand", L, "if self.disabled(d, &label) || !h.pending(port) {", "if self.disabled(d, &label) {"),
    ("demand never throttles", L, "            if r.fails >= MAX_FAILS {\n                if !matches!", "            if false {\n                if !matches!"),
    ("keepalive never throttles", L, "            if self.jobs[i].as_ref().unwrap().fails >= MAX_FAILS {", "            if false {"),
    ("service port not renewed after exit", L, "                self.renew_port(h, s);\n            }\n        }\n        let r = self.jobs[i]", "            }\n        }\n        let r = self.jobs[i]"),
    ("unload leaks idle receive rights", L, "                if !svc.active {\n                    h.mod_refs(svc.port, RIGHT_RECEIVE, -1);", "                if false {\n                    h.mod_refs(svc.port, RIGHT_RECEIVE, -1);"),
    ("pid domain outlives its app", L, "        if self.has_domain(Domain::Pid(pid)) {\n            self.close_domain", "        if false {\n            self.close_domain"),
    ("unknown routine not reported", L, "                self.unsupported(h, what);\n                return (error_reply(out, req, MIG_BAD_ID), None);", "                return (error_reply(out, req, MIG_BAD_ID), None);"),
    ("RunAtLoad ignored", L, "        if run && !self.disabled(d, &label) {", "        if false {"),
    ("duplicate service name loads", L, "            if self.find_svc(d, s.name.as_bytes()).is_some()\n                ||", "            if false\n                ||"),
    ("launchctl lets users act on system", C, "        uid == 0\n            ||", "        true\n            ||"),
    ("kickstart ignores disable", C, "            if ld.disabled(d, l) {\n                return err(", "            if false {\n                return err("),
    ("refused plist key accepted", J, "        if v.get(k).is_some() {\n            return Err(JobError::Unsupported(String::from(*what)));", "        if false {\n            return Err(JobError::Unsupported(String::from(*what)));"),
    ("session type ignored", J, "    if !types.iter().any(|t| t == session) {", "    if false {"),
    ("xpc Application service not per-app", J, "        \"Application\" => Domain::Pid(owner),", "        \"Application\" => parent,"),
    ("binary cycle not detected", X, "        if path.contains(&obj) {", "        if false {"),
    ("xml depth unbounded", X, "        if depth > MAX_DEPTH {\n            return Err(\"too_deep\");\n        }\n        match name {", "        match name {"),
]


def main():
    tmp = tempfile.mkdtemp(prefix="tirol-y01-mutants-")
    target = os.path.join(tmp, "target")
    try:
        for dep in ("kernel/memory", "kernel/mach", "runtime/mig"):
            shutil.copytree(os.path.join(ROOT, dep), os.path.join(tmp, dep),
                            ignore=shutil.ignore_patterns("target", "evidence"))
        crate = os.path.join(tmp, "system", "launchd")
        shutil.copytree(HERE, crate, ignore=shutil.ignore_patterns("target", "evidence", "third_party"))
        env = dict(os.environ, CARGO_TARGET_DIR=target)
        test = ["cargo", "test", "--quiet", "--locked"]
        base = subprocess.run(test, cwd=crate, env=env, capture_output=True)
        if base.returncode != 0:
            sys.exit("unmutated tests fail:\n" + base.stderr.decode()[-2000:])
        survivors = []
        for name, path, old, new in MUTANTS:
            p = os.path.join(crate, path)
            src = open(p).read()
            if src.count(old) != 1:
                sys.exit(f"mutant '{name}': pattern found {src.count(old)} times in {path}")
            open(p, "w").write(src.replace(old, new))
            try:
                r = subprocess.run(test, cwd=crate, env=env, capture_output=True, timeout=300)
                failed = r.returncode != 0
            except subprocess.TimeoutExpired:
                failed = True
            open(p, "w").write(src)
            print(f"{'killed' if failed else 'SURVIVED':8} {name}", flush=True)
            if not failed:
                survivors.append(name)
        print(f"{len(MUTANTS) - len(survivors)}/{len(MUTANTS)} mutants killed")
        sys.exit(1 if survivors else 0)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    main()
