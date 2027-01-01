#!/usr/bin/env python3
"""Local fake of the few `aws` CLI calls ami.py makes. Test configuration only: it proves
the script's call sequence, tagging and clean-up logic, never that AWS accepts the image.

State lives in $FAKE_AWS_STATE (JSON); each call is appended to $FAKE_AWS_LOG.
$FAKE_AWS_FAIL names one "service op" (e.g. "ec2 register-image") that fails.
$FAKE_AWS_EXPECT_KEY is the access key the caller must pass; ambient config must be off.
"""
import json
import os
import sys


def opt(args, name, default=None):
    return args[args.index(name) + 1] if name in args else default


def main():
    args = sys.argv[1:]
    with open(os.environ["FAKE_AWS_LOG"], "a") as f:
        f.write(json.dumps(args) + "\n")
    if os.environ.get("AWS_ACCESS_KEY_ID") != os.environ["FAKE_AWS_EXPECT_KEY"]:
        print("fake aws: wrong or missing credentials", file=sys.stderr)
        return 255
    if os.environ.get("AWS_PROFILE") or os.environ.get("AWS_CONFIG_FILE") != os.devnull:
        print("fake aws: ambient AWS config leaked in", file=sys.stderr)
        return 255
    while args and args[0].startswith("--"):
        args = args[2:]
    service, op, rest = args[0], args[1], args[2:]
    if os.environ.get("FAKE_AWS_FAIL") == f"{service} {op}":
        print(f"An error occurred (InjectedFault) when calling {op}", file=sys.stderr)
        return 254
    path = os.environ["FAKE_AWS_STATE"]
    st = json.load(open(path)) if os.path.exists(path) else {
        "objects": {}, "tasks": {}, "snapshots": {}, "images": {}, "n": 0}

    def new(prefix):
        st["n"] += 1
        return f"{prefix}-{st['n']:017x}"

    def tagged(spec):
        return spec and "Key=tirol," in spec
    out = {}
    if (service, op) == ("s3api", "put-object"):
        tagging = opt(rest, "--tagging", "")
        st["objects"][opt(rest, "--key")] = {"tirol": tagging.startswith("tirol=")}
    elif (service, op) == ("s3api", "delete-object"):
        st["objects"].pop(opt(rest, "--key"), None)
    elif (service, op) == ("s3api", "list-objects-v2"):
        pre = opt(rest, "--prefix", "")
        keys = [k for k in st["objects"] if k.startswith(pre)]
        out = {"Contents": [{"Key": k} for k in keys]} if keys else {}
    elif (service, op) == ("ec2", "import-snapshot"):
        if "Format=RAW" not in opt(rest, "--disk-container"):
            return 252
        t = new("import-snap")
        st["tasks"][t] = {"tirol": tagged(opt(rest, "--tag-specifications")), "polls": 0}
        out = {"ImportTaskId": t}
    elif (service, op) == ("ec2", "describe-import-snapshot-tasks"):
        if "--import-task-ids" in rest:
            t = st["tasks"][opt(rest, "--import-task-ids")]
            t["polls"] += 1
            d = {"Status": "active"}
            if t["polls"] >= 2:
                if "snap" not in t:
                    t["snap"] = new("snap")
                    st["snapshots"][t["snap"]] = {"tirol": False}
                d = {"Status": "completed", "SnapshotId": t["snap"]}
            t["status"] = d["Status"]
            out = {"ImportSnapshotTasks": [{"SnapshotTaskDetail": d}]}
        else:
            out = {"ImportSnapshotTasks": [
                {"ImportTaskId": k, "SnapshotTaskDetail": {"Status": v.get("status", "active")}}
                for k, v in st["tasks"].items() if v["tirol"]]}
    elif (service, op) == ("ec2", "cancel-import-task"):
        st["tasks"][opt(rest, "--import-task-id")]["status"] = "deleted"
    elif (service, op) == ("ec2", "create-tags"):
        if "Key=tirol," in opt(rest, "--tags"):
            st["snapshots"][opt(rest, "--resources")]["tirol"] = True
    elif (service, op) == ("ec2", "register-image"):
        bdm = opt(rest, "--block-device-mappings")
        snap = bdm.split("SnapshotId=")[1].split(",")[0]
        if snap not in st["snapshots"]:
            return 253
        i = new("ami")
        st["images"][i] = {"tirol": tagged(opt(rest, "--tag-specifications")),
                           "arch": opt(rest, "--architecture"), "boot": opt(rest, "--boot-mode"),
                           "snap": snap}
        out = {"ImageId": i}
    elif (service, op) == ("ec2", "deregister-image"):
        st["images"].pop(opt(rest, "--image-id"))
    elif (service, op) == ("ec2", "delete-snapshot"):
        s = opt(rest, "--snapshot-id")
        if any(v["snap"] == s for v in st["images"].values()):
            print("snapshot in use by an AMI", file=sys.stderr)
            return 254
        st["snapshots"].pop(s)
    elif (service, op) == ("ec2", "describe-images"):
        out = {"Images": [{"ImageId": k} for k, v in st["images"].items() if v["tirol"]]}
    elif (service, op) == ("ec2", "describe-snapshots"):
        out = {"Snapshots": [{"SnapshotId": k} for k, v in st["snapshots"].items() if v["tirol"]]}
    else:
        print(f"fake aws: unsupported {service} {op}", file=sys.stderr)
        return 252
    json.dump(st, open(path, "w"))
    print(json.dumps(out))
    return 0


if __name__ == "__main__":
    sys.exit(main())
