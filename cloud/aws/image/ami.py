#!/usr/bin/env python3
"""EC04 AWS steps: upload the checked image, import it as an EBS snapshot, register an
arm64 UEFI AMI, and delete all of it again. Every resource is tagged `tirol`.

    ami.py create --image disk.raw --manifest image.json --bucket B [--region R] [--live]
    ami.py delete --state STATE.json [--live]
    ami.py verify-clean --bucket B [--region R] [--live]

Without --live nothing is executed: each `aws` command is printed (no credentials in it)
and the run stops there. With --live:

- credentials come only from AWS_DEV_ACCESS_KEY_ID, AWS_DEV_SECRET_ACCESS_KEY and the
  optional AWS_DEV_SESSION_TOKEN / AWS_DEV_REGION; they are mapped into the `aws`
  child's environment and never printed or written. Any ambient AWS_* variable,
  profile or config file is ignored (AWS_CONFIG_FILE / AWS_SHARED_CREDENTIALS_FILE
  point at /dev/null), and the script refuses to run under CI.
- `create` runs mkimage's check on the image and the manifest first; a refused image
  leaves before any AWS call. It records each resource in a state file as soon as it
  exists, and if a later step fails it deletes what it made and then runs verify-clean.
- `delete` deregisters the AMI, deletes the snapshot and the S3 object, then runs
  verify-clean.
- `verify-clean` lists AMIs and snapshots owned by this account with the tag key `tirol`,
  active import-snapshot tasks with that tag, and objects under the EC04 S3 prefix; it
  exits 1 if any remain.

Boot path and import follow the public AWS CLI reference (s3api put-object,
ec2 import-snapshot, describe-import-snapshot-tasks, register-image --boot-mode uefi,
deregister-image, delete-snapshot). import-snapshot needs the account's `vmimport`
service role with read access to the bucket. Standard library only. Original code.
"""
import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import mkimage  # noqa: E402

TAG_KEY = "tirol"
TAG_VALUE = "EC04"
PREFIX = "tirol/ec04/"
DEFAULT_REGION = "us-east-1"
ROOT_DEVICE = "/dev/xvda"
IMPORT_POLL_S = 15
IMPORT_TIMEOUT_S = 3600


class Stop(Exception):
    pass


def tags(resource_type):
    return f"ResourceType={resource_type},Tags=[{{Key={TAG_KEY},Value={TAG_VALUE}}}]"


class Aws:
    """Runs `aws` with AWS_DEV_* credentials, or only prints the command (dry run)."""

    def __init__(self, live: bool, region: str, log=print):
        self.live, self.region, self.log = live, region, log
        self.env = None
        if live:
            if os.environ.get("CI") or os.environ.get("GITHUB_ACTIONS"):
                raise Stop("refusing to call AWS under CI")
            need = ("AWS_DEV_ACCESS_KEY_ID", "AWS_DEV_SECRET_ACCESS_KEY")
            missing = [k for k in need if not os.environ.get(k)]
            if missing:
                raise Stop(f"missing {', '.join(missing)} in the environment")
            env = {k: v for k, v in os.environ.items() if not k.startswith("AWS_")}
            env.update({
                "AWS_ACCESS_KEY_ID": os.environ["AWS_DEV_ACCESS_KEY_ID"],
                "AWS_SECRET_ACCESS_KEY": os.environ["AWS_DEV_SECRET_ACCESS_KEY"],
                "AWS_CONFIG_FILE": os.devnull,
                "AWS_SHARED_CREDENTIALS_FILE": os.devnull,
                "AWS_PAGER": "",
            })
            if os.environ.get("AWS_DEV_SESSION_TOKEN"):
                env["AWS_SESSION_TOKEN"] = os.environ["AWS_DEV_SESSION_TOKEN"]
            self.env = env

    def __call__(self, *args, check=True):
        cmd = ["aws", "--region", self.region, "--output", "json", *args]
        self.log("+ " + " ".join(cmd))
        if not self.live:
            return None
        p = subprocess.run(cmd, env=self.env, capture_output=True, text=True)
        if p.returncode != 0:
            # stderr from the CLI carries the AWS error, never the credentials.
            if check:
                raise Stop(f"aws {args[0]} {args[1]} failed: {p.stderr.strip()[:500]}")
            return None
        return json.loads(p.stdout) if p.stdout.strip() else {}


def save(state_path: Path, state):
    tmp = state_path.with_name(state_path.name + ".tmp")
    tmp.write_text(json.dumps(state, indent=2, sort_keys=True) + "\n")
    tmp.replace(state_path)


def create(aws: Aws, image: Path, manifest: Path, bucket: str, state_path: Path, name: str,
           sleep=time.sleep):
    report = mkimage.check(image.read_bytes(), json.loads(manifest.read_text()))
    key = f"{PREFIX}{report['sha256'][:16]}.raw"
    name = name or f"tirol-ec04-{report['sha256'][:12]}"
    state = {"v": 0, "region": aws.region, "bucket": bucket, "key": key,
             "image_sha256": report["sha256"], "name": name}
    if aws.live:
        save(state_path, state)
    try:
        aws("s3api", "put-object", "--bucket", bucket, "--key", key, "--body", str(image),
            "--tagging", f"{TAG_KEY}={TAG_VALUE}")
        state["s3_object"] = True
        if aws.live:
            save(state_path, state)
        r = aws("ec2", "import-snapshot", "--description", name,
                "--disk-container",
                f"Format=RAW,Description={name},UserBucket={{S3Bucket={bucket},S3Key={key}}}",
                "--tag-specifications", tags("import-snapshot-task"))
        if not aws.live:
            aws("ec2", "describe-import-snapshot-tasks", "--import-task-ids", "<import-task-id>")
            aws("ec2", "create-tags", "--resources", "<snapshot-id>",
                "--tags", f"Key={TAG_KEY},Value={TAG_VALUE}")
            register(aws, name, "<snapshot-id>")
            return state
        task = r["ImportTaskId"]
        state["import_task"] = task
        save(state_path, state)
        deadline = time.monotonic() + IMPORT_TIMEOUT_S
        while True:
            d = aws("ec2", "describe-import-snapshot-tasks", "--import-task-ids", task)
            detail = d["ImportSnapshotTasks"][0]["SnapshotTaskDetail"]
            if detail.get("SnapshotId"):
                state["snapshot"] = detail["SnapshotId"]
                save(state_path, state)
            status = detail.get("Status")
            if status == "completed":
                break
            if status in ("deleted", "deleting", "error") or time.monotonic() > deadline:
                raise Stop(f"import-snapshot {status}: {detail.get('StatusMessage', '')}")
            sleep(IMPORT_POLL_S)
        aws("ec2", "create-tags", "--resources", state["snapshot"],
            "--tags", f"Key={TAG_KEY},Value={TAG_VALUE}")
        r = register(aws, name, state["snapshot"])
        state["ami"] = r["ImageId"]
        save(state_path, state)
        return state
    except Stop:
        if aws.live:
            aws.log("create failed; deleting what it made")
            delete(aws, state, state_path)
        raise


def register(aws: Aws, name, snapshot):
    return aws("ec2", "register-image", "--name", name, "--architecture", "arm64",
               "--boot-mode", "uefi", "--virtualization-type", "hvm", "--ena-support",
               "--imds-support", "v2.0", "--root-device-name", ROOT_DEVICE,
               "--block-device-mappings",
               f"DeviceName={ROOT_DEVICE},Ebs={{SnapshotId={snapshot},"
               f"DeleteOnTermination=true,VolumeType=gp3}}",
               "--tag-specifications", tags("image"))


def delete(aws: Aws, state, state_path: Path = None):
    """Delete in dependency order; keep going past errors, then verify."""
    errors = []
    if state.get("ami"):
        if aws("ec2", "deregister-image", "--image-id", state["ami"], check=False) is None and aws.live:
            errors.append("deregister-image")
    if state.get("import_task") and not state.get("snapshot"):
        aws("ec2", "cancel-import-task", "--import-task-id", state["import_task"], check=False)
    if state.get("snapshot"):
        if aws("ec2", "delete-snapshot", "--snapshot-id", state["snapshot"], check=False) is None and aws.live:
            errors.append("delete-snapshot")
    if state.get("s3_object"):
        if aws("s3api", "delete-object", "--bucket", state["bucket"], "--key", state["key"],
               check=False) is None and aws.live:
            errors.append("delete-object")
    if state_path and aws.live and not errors:
        state = dict(state, deleted=True)
        save(state_path, state)
    left = verify_clean(aws, state["bucket"])
    if errors or left:
        raise Stop(f"delete incomplete: failed {errors}, left {left}")


def verify_clean(aws: Aws, bucket):
    """Return the list of tirol-tagged resources (or EC04 objects) that still exist."""
    f = f"Name=tag-key,Values={TAG_KEY}"
    imgs = aws("ec2", "describe-images", "--owners", "self", "--filters", f)
    snaps = aws("ec2", "describe-snapshots", "--owner-ids", "self", "--filters", f)
    tasks = aws("ec2", "describe-import-snapshot-tasks", "--filters", f)
    objs = aws("s3api", "list-objects-v2", "--bucket", bucket, "--prefix", PREFIX)
    if not aws.live:
        return []
    left = [i["ImageId"] for i in imgs.get("Images", [])]
    left += [s["SnapshotId"] for s in snaps.get("Snapshots", [])]
    left += [t["ImportTaskId"] for t in tasks.get("ImportSnapshotTasks", [])
             if t.get("SnapshotTaskDetail", {}).get("Status") not in ("completed", "deleted")]
    left += [f"s3://{bucket}/{o['Key']}" for o in objs.get("Contents", [])]
    return left


def main(argv=None, sleep=time.sleep):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--live", action="store_true", help="really call AWS (default: print only)")
    ap.add_argument("--region", default=os.environ.get("AWS_DEV_REGION") or DEFAULT_REGION)
    sub = ap.add_subparsers(dest="cmd", required=True)
    c = sub.add_parser("create")
    c.add_argument("--image", type=Path, required=True)
    c.add_argument("--manifest", type=Path, required=True)
    c.add_argument("--bucket", required=True)
    c.add_argument("--state", type=Path, default=Path("build/ec04/aws-state.json"))
    c.add_argument("--name", default="")
    d = sub.add_parser("delete")
    d.add_argument("--state", type=Path, required=True)
    v = sub.add_parser("verify-clean")
    v.add_argument("--bucket", required=True)
    a = ap.parse_args(argv)
    try:
        aws = Aws(a.live, a.region)
        if a.cmd == "create":
            if a.live and a.state.exists() and not json.loads(a.state.read_text()).get("deleted"):
                raise Stop(f"{a.state} holds live resources; delete them first")
            st = create(aws, a.image, a.manifest, a.bucket, a.state, a.name, sleep=sleep)
            print(json.dumps({k: st.get(k) for k in ("ami", "snapshot", "bucket", "key")}))
        elif a.cmd == "delete":
            state = json.loads(a.state.read_text())
            aws.region = state["region"]
            delete(aws, state, a.state)
            print("deleted; verify-clean: nothing tagged tirol left")
        else:
            left = verify_clean(aws, a.bucket)
            if left:
                print("NOT CLEAN: " + " ".join(left))
                return 1
            print("clean" if a.live else "dry run: nothing executed")
    except mkimage.Refused as e:
        print(f"REFUSED (nothing uploaded): {e}", file=sys.stderr)
        return 2
    except Stop as e:
        print(f"STOPPED: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
