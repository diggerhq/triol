"""Test-only Linux stand-ins for APIs absent from N04. No native claims."""
import json
import os
from pathlib import Path
import shutil
import tempfile
import unittest


def enumerate_tree(root, options, follow):
    def visit(directory):
        for entry in directory.iterdir():
            if "hidden" in options and entry.name.startswith("."):
                continue
            yield str(entry.relative_to(root))
            if "descendants" in options or ("packages" in options and entry.suffix == ".app"):
                continue
            if (follow or not entry.is_symlink()) and entry.is_dir():
                yield from visit(entry)

    return sorted(visit(root))


def transfer(root, operation):
    src, dst = root / "source", root / "target"
    result = {}
    try:
        if operation.startswith("replace"):
            if operation.endswith("keep_backup"):
                shutil.copyfile(dst, root / "backup")
            src.replace(dst)
        elif operation.startswith("copy"):
            with dst.open("xb") as output:
                output.write(src.read_bytes())
            result["independent"] = not src.samefile(dst)
        else:
            # Single-threaded fixture. POSIX rename alone overwrites a collision.
            if dst.exists():
                raise FileExistsError(dst)
            src.rename(dst)
    except FileExistsError:
        result["error"] = ["NSCocoaErrorDomain", 516]
    return result | {p.name: p.read_text() for p in root.iterdir()}


def observe(root, name, options, follow):
    if options is not None:
        tree = root / "tree"
        for path in ["tree/.hidden", "tree/Demo.app/info", "tree/dir/item", "outside/leak"]:
            (root / path).parent.mkdir(parents=True, exist_ok=True)
            (root / path).touch()
        (tree / "alias").symlink_to("../outside")
        return enumerate_tree(tree, options, follow)

    src = root / "source"
    src.write_bytes(b"data")
    if name == "standardize":
        path = os.path.join(root, "folder/./sub/../report.txt")
        return os.path.relpath(os.path.normpath(path), root)
    if name == "reference_after_move":
        with src.open() as handle:
            src.rename(root / "renamed")
            src.touch()
            identity = os.fstat(handle.fileno())
            return next(p.name for p in root.iterdir() if os.path.samestat(p.stat(), identity))
    if name == "read_missing":
        try:
            (root / "absent").read_bytes()
        except FileNotFoundError:
            return ["NSCocoaErrorDomain", 260]
        raise AssertionError("missing read succeeded")
    if name == "directory":
        return {"isDirectory": root.is_dir()}
    if name in ("resources", "attributes"):
        src.chmod(0o640)
        os.utime(src, (1700000000, 1700000000))
        st = src.stat()
        if name == "resources":
            return dict(isDirectory=src.is_dir(), fileSize=st.st_size, contentModificationDate=st.st_mtime)
        return dict(NSFileType="NSFileTypeRegular" if src.is_file() else "other",
                    NSFileSize=st.st_size, NSFileModificationDate=st.st_mtime,
                    NSFilePosixPermissions=st.st_mode & 0o777)
    if name.startswith("replace") or name.endswith("collision"):
        (root / "target").write_text("old")
    if name in ("copy", "move", "replace", "replace_keep_backup", "copy_collision", "move_collision"):
        return transfer(root, name)
    raise ValueError(name)


class HostModel(unittest.TestCase):
    def test_vectors(self):
        vectors = json.loads(Path("vectors.json").read_text())
        self.assertEqual(vectors["v"], 0)
        self.assertEqual(len(vectors["cases"]), 16)
        mutant = os.getenv("FOLLOW_MUTANT") == "1"
        for name, expected in vectors["cases"].items():
            if mutant and name != "skip_packages_no_follow":
                continue
            options = None
            if name in ("enumerate", "skip_packages_no_follow", "skip_hidden", "shallow"):
                options, expected = expected
            with self.subTest(vector=name), tempfile.TemporaryDirectory() as tmp:
                actual = observe(Path(tmp), name, options, mutant)
                if name == "skip_packages_no_follow":
                    self.assertNotIn("alias/leak", actual)
                self.assertEqual(actual, expected, name)
                print("MODEL OK", name)


if __name__ == "__main__":
    unittest.main()
