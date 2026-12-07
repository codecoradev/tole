#!/usr/bin/env python3
"""Self-test of scripts/arch-desktop.py and `scripts/arch-check.sh desktop` (F1.3 condition 6).

Run: python3 scripts/test_arch_desktop.py
(scripts/test_arch_lint.py imports these classes, so the CI step that runs it
runs this file too.)

The rules are pure functions, so most tests feed package data to them. The
wrapper tests drive the real shell script with a stub `cargo` (CARGO=...) over
fixture trees, to prove the gate fails closed; a last group runs the real cargo
on a fixture workspace and on the committed `desktop/`.
"""
import importlib.util
import json
import os
import stat
import subprocess
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
spec = importlib.util.spec_from_file_location("arch_desktop", os.path.join(HERE, "arch-desktop.py"))
dk = importlib.util.module_from_spec(spec)
spec.loader.exec_module(dk)
arch = dk.arch

RUNE_SRC = "git+https://github.com/anomalyco/rune?rev=048528dc35f0a7499887f334330fd9704cdd8e51"


def dep(name, kind="normal", source=None):
    return {"name": name, "kind": kind, "source": source}


def pkg(name, kind, deps=()):
    """deps: names (normal), (name, kind) pairs or dep dicts."""
    out = []
    for d in deps:
        out.append(d if isinstance(d, dict) else dep(d) if isinstance(d, str) else dep(*d))
    return {"name": name, "manifest": f"{name}/Cargo.toml", "dir": f"/ws/{name}", "kind": kind, "deps": out, "targets": []}


def shipped():
    """The shape of desktop/ today."""
    return [
        pkg("tole-rune-ui", "ui", ["tole-desktop-model", "rune", dep("rune-kit", source=RUNE_SRC)]),
        pkg("tole-rune-harness", "bin", ["rune", "rune-kit", "tole-desktop-model", "tole-rune-ui",
                                         dep("procwatch", source=RUNE_SRC)]),
    ]


def run(packages):
    found = []
    kinds = dk.check_desktop(packages, lambda p, l, m: found.append((p, l, m)))
    return kinds, found


class KindRules(unittest.TestCase):
    def test_the_shape_of_desktop_today_passes(self):
        kinds, found = run(shipped())
        self.assertEqual(found, [])
        self.assertEqual(kinds, {"tole-rune-ui": "ui", "tole-rune-harness": "bin"})

    def test_a_desktop_crate_without_a_kind_fails_naming_its_manifest(self):
        pk = shipped() + [pkg("tole-rune-pages", None)]
        _, found = run(pk)
        self.assertEqual(len(found), 1, found)
        self.assertEqual(found[0][0], "tole-rune-pages/Cargo.toml")
        self.assertIn("no kind", found[0][2])

    def test_an_unknown_kind_fails(self):
        _, found = run(shipped() + [pkg("x", "kernel")])
        self.assertEqual(len(found), 1, found)
        self.assertIn("unknown kind", found[0][2])

    def test_a_toolkit_dependency_in_a_kind_core_crate_fails(self):
        for toolkit in (dep("gpui"), dep("gpui-component"), dep("zed-sum-tree"), dep("crossterm"), dep("ratatui"),
                        dep("rune"), dep("rune-kit"), dep("Rune_Kit"), dep("procwatch", source=RUNE_SRC),
                        dep("renamed", source=RUNE_SRC)):
            for kind in ("core", "engine", "integration", "os", "feature", "app", "ffi"):
                with self.subTest(toolkit=toolkit["name"], kind=kind):
                    _, found = run(shipped() + [pkg("low", kind, [toolkit])])
                    self.assertEqual(len(found), 1, found)
                    self.assertIn("UI toolkit", found[0][2])
                    self.assertEqual(found[0][0], "low/Cargo.toml")

    def test_the_toolkit_is_allowed_in_ui_feature_ui_and_bin(self):
        for kind in ("ui", "feature-ui", "bin"):
            with self.subTest(kind=kind):
                _, found = run(shipped() + [pkg("top", kind, ["rune", "gpui", dep("procwatch", source=RUNE_SRC)])])
                self.assertEqual(found, [])

    def test_a_workspace_crate_named_like_rune_is_not_the_toolkit(self):
        # `rune-glue` matches the toolkit predicate by its name, but it is a member of
        # the workspace: only the matrix may speak, not the toolkit rule as well.
        _, found = run(shipped() + [pkg("rune-glue", "ui"), pkg("low", "app", ["rune-glue"])])
        self.assertEqual(len(found), 1, found)
        self.assertIn("low (app) depends on rune-glue (ui)", found[0][2])

    def test_the_matrix_applies_to_desktop_crates(self):
        _, found = run(shipped() + [pkg("low", "core", ["tole-rune-harness"])])
        self.assertEqual(len(found), 1, found)
        self.assertIn("low (core) depends on tole-rune-harness (bin)", found[0][2])

    def test_dev_dependencies_are_not_checked_for_the_toolkit(self):
        _, found = run(shipped() + [pkg("low", "core", [("rune", "dev")])])
        self.assertEqual(found, [])


class RuneUiRules(unittest.TestCase):
    def test_the_crate_must_exist(self):
        _, found = run([shipped()[1]])
        self.assertTrue(any("tole-rune-ui: the crate is not a member" in m for _, _, m in found), found)

    def test_the_crate_must_be_kind_ui(self):
        for kind in ("app", "bin", "core", "feature-ui"):
            with self.subTest(kind=kind):
                pk = shipped()
                pk[0]["kind"] = kind
                _, found = run(pk)
                self.assertTrue(any("tole-rune-ui is kind" in m and "must be ui" in m for _, _, m in found), found)

    def test_only_the_model_and_the_toolkit_are_allowed(self):
        for extra in ("serde", "tole-client", "anyhow", "tole-rune-harness"):
            with self.subTest(extra=extra):
                pk = shipped()
                pk[0]["deps"].append(dep(extra))
                _, found = run(pk)
                self.assertTrue(any("tole-rune-ui depends on" in m and extra in m for _, _, m in found), found)

    def test_dev_and_build_dependencies_of_the_ui_crate_are_free(self):
        pk = shipped()
        pk[0]["deps"] += [dep("serde_json", "dev"), dep("cc", "build")]
        self.assertEqual(run(pk)[1], [])

    def test_no_crate_lists_the_session_host_in_any_kind_of_dependency(self):
        for host in ("tole-cli", "tole-core", "tole-tui"):
            for kind in ("normal", "dev", "build"):
                with self.subTest(host=host, kind=kind):
                    pk = shipped()
                    pk[1]["deps"].append(dep(host, kind))
                    _, found = run(pk)
                    self.assertTrue(any("thin client" in m and host in m for _, _, m in found), found)


class SizeRules(unittest.TestCase):
    def check(self, files, crates):
        found = []
        dk.check_sizes(files, crates, lambda p, l, m: found.append((p, l, m)))
        return found

    def test_500_lines_pass_and_501_fail(self):
        self.assertEqual(self.check({"a/src/x.rs": 500}, {"a": 500}), [])
        found = self.check({"a/src/x.rs": 501}, {"a": 501})
        self.assertEqual(len(found), 1, found)
        self.assertEqual(found[0][0], "a/src/x.rs")
        self.assertIn("501 lines", found[0][2])
        self.assertIn("no allow-list", found[0][2])

    def test_a_crate_at_60000_passes_and_over_it_fails(self):
        self.assertEqual(self.check({}, {"a": 60000}), [])
        found = self.check({}, {"a": 60001})
        self.assertEqual(len(found), 1, found)
        self.assertIn("crate a: src/ has 60001 lines", found[0][2])


# ---- the wrapper over fixture trees (stub cargo) -------------------------------------------------


def metadata(packages, tole_members=True):
    """cargo metadata as the stub prints it: packages under @ROOT@/<name>/."""
    return json.dumps({
        "workspace_members": [f"id-{p['name']}" for p in packages],
        "packages": [{
            "id": f"id-{p['name']}",
            "name": p["name"],
            "manifest_path": f"@ROOT@/{p['name']}/Cargo.toml",
            "metadata": {"tole": {"kind": p["kind"]}} if p["kind"] else None,
            "dependencies": [{"name": d["name"], "kind": None if d["kind"] == "normal" else d["kind"], "source": d["source"]}
                             for d in p["deps"]],
            "targets": [{"src_path": f"@ROOT@/{p['name']}/src/lib.rs"}],
        } for p in packages],
    })


def stub_cargo(directory, stdout, code=0):
    path = os.path.join(directory, "cargo")
    with open(path, "w") as f:
        f.write("#!/bin/sh\n")
        if code:
            f.write(f"echo 'stub cargo failure' >&2\nexit {code}\n")
        else:
            f.write("cat <<'JSON'\n" + stdout + "\nJSON\n")
    os.chmod(path, os.stat(path).st_mode | stat.S_IEXEC)
    return path


def rs(n):
    return "fn f() {}\n" * n


def tree(root, files):
    for rel, content in files.items():
        path = os.path.join(root, rel)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "wb") as f:
            f.write(content if isinstance(content, bytes) else content.encode())


def fixture(packages=None, extra=None):
    """Files of a clean two-crate desktop/ fixture (the stub metadata names the crates)."""
    files = {"Cargo.toml": "[workspace]\nmembers = []\n"}
    for p in packages or shipped():
        files[f"{p['name']}/Cargo.toml"] = f"[package]\nname = \"{p['name']}\"\n"
        files[f"{p['name']}/src/lib.rs"] = rs(10)
    files.update(extra or {})
    return files


class Wrapper(unittest.TestCase):
    def check(self, files=None, packages=None, stdout=None, code=0, mode="desktop"):
        packages = packages or shipped()
        with tempfile.TemporaryDirectory() as d:
            root = os.path.join(d, "desktop")
            os.mkdir(root)
            tree(root, files if files is not None else fixture(packages))
            out = (stdout if stdout is not None else metadata(packages)).replace("@ROOT@", root)
            env = dict(os.environ, CARGO=stub_cargo(d, out, code))
            done = subprocess.run(["bash", os.path.join(HERE, "arch-check.sh"), mode, root], capture_output=True, text=True, env=env)
        return done.returncode, done.stdout + done.stderr

    def test_a_clean_tree_passes(self):
        rc, out = self.check()
        self.assertEqual(rc, 0, out)
        self.assertIn("arch-check (desktop): ok", out)
        self.assertIn("desktop: 2 crates", out)

    def test_a_file_of_500_lines_passes_and_501_fails_naming_the_file(self):
        rc, out = self.check(fixture(extra={"tole-rune-ui/src/big.rs": rs(500)}))
        self.assertEqual(rc, 0, out)
        rc, out = self.check(fixture(extra={"tole-rune-ui/src/big.rs": rs(501)}))
        self.assertEqual(rc, 1, out)
        self.assertIn("tole-rune-ui/src/big.rs:1: 501 lines", out)
        rc, out = self.check(fixture(extra={"tole-rune-ui/tests/big.rs": rs(501)}))
        self.assertEqual(rc, 1, out)
        self.assertIn("tole-rune-ui/tests/big.rs", out)

    def test_a_crate_src_of_60000_lines_passes_and_60001_fails(self):
        many = {f"tole-rune-ui/src/m{i}.rs": rs(500) for i in range(119)}  # 119 * 500 + 10 (lib.rs) + 490
        many["tole-rune-ui/src/last.rs"] = rs(490)
        rc, out = self.check(fixture(extra=many))
        self.assertEqual(rc, 0, out)
        many["tole-rune-ui/src/last.rs"] = rs(491)
        rc, out = self.check(fixture(extra=many))
        self.assertEqual(rc, 1, out)
        self.assertIn("crate tole-rune-ui: src/ has 60001 lines", out)

    def test_an_allow_list_entry_cannot_excuse_a_desktop_file(self):
        files = fixture(extra={"tole-rune-ui/src/big.rs": rs(501), "scripts/arch-size-allow.txt": "file tole-rune-ui/src/big.rs 501\n"})
        rc, out = self.check(files)
        self.assertEqual(rc, 1, out)
        self.assertIn("501 lines", out)

    def test_a_crate_without_a_kind_fails_naming_its_manifest(self):
        pk = shipped() + [pkg("tole-rune-pages", None)]
        rc, out = self.check(packages=pk)
        self.assertEqual(rc, 1, out)
        self.assertIn("tole-rune-pages/Cargo.toml:1: tole-rune-pages: no kind", out)

    def test_a_toolkit_dependency_in_a_kind_core_crate_fails(self):
        pk = shipped() + [pkg("tole-rune-core", "core", ["gpui"])]
        rc, out = self.check(packages=pk)
        self.assertEqual(rc, 1, out)
        self.assertIn("tole-rune-core (core) depends on the UI toolkit package gpui", out)
        pk = shipped() + [pkg("tole-rune-core", "core", [dep("rune", source=RUNE_SRC)])]
        rc, out = self.check(packages=pk)
        self.assertEqual(rc, 1, out)
        self.assertIn("UI toolkit package rune", out)

    def test_the_ui_crate_with_a_stray_dependency_fails(self):
        pk = shipped()
        pk[0]["deps"].append(dep("tole-client"))
        rc, out = self.check(packages=pk)
        self.assertEqual(rc, 1, out)
        self.assertIn("tole-rune-ui depends on tole-client", out)

    def test_a_cargo_toml_outside_members_fails(self):
        rc, out = self.check(fixture(extra={"stray/Cargo.toml": "[package]\nname = \"stray\"\n", "stray/src/lib.rs": rs(1)}))
        self.assertEqual(rc, 1, out)
        self.assertIn("stray/Cargo.toml:1: a Cargo.toml that is not a member", out)
        rc, out = self.check(fixture(extra={"target/x/Cargo.toml": "[package]\n"}))  # cargo's own output is pruned
        self.assertEqual(rc, 0, out)

    def test_a_target_outside_the_measured_directories_fails(self):
        meta = json.loads(metadata(shipped()))
        meta["packages"][0]["targets"].append({"src_path": "@ROOT@/tole-rune-ui/gen/huge.rs"})
        rc, out = self.check(stdout=json.dumps(meta))
        self.assertEqual(rc, 1, out)
        self.assertIn("tole-rune-ui: the target tole-rune-ui/gen/huge.rs is outside", out)
        meta["packages"][0]["targets"][-1] = {"src_path": "@ROOT@/tole-rune-ui/build.rs"}
        rc, out = self.check(fixture(extra={"tole-rune-ui/build.rs": rs(3)}), stdout=json.dumps(meta))
        self.assertEqual(rc, 0, out)

    def assert_not_passed(self, rc, out):
        self.assertEqual(rc, 2, out)
        self.assertIn("NOT passed", out)
        self.assertNotIn(": ok", out)

    def test_cargo_failure_fails_closed(self):
        self.assert_not_passed(*self.check(code=101))

    def test_unreadable_and_empty_metadata_fail_closed(self):
        self.assert_not_passed(*self.check(stdout="this is not json"))
        self.assert_not_passed(*self.check(stdout=json.dumps({"workspace_members": [], "packages": []})))

    def test_a_root_without_a_manifest_fails_closed(self):
        self.assert_not_passed(*self.check(files={"README": "x"}))

    def test_a_crate_without_source_fails_closed(self):
        files = fixture()
        del files["tole-rune-ui/src/lib.rs"]
        self.assert_not_passed(*self.check(files))

    def test_a_source_that_is_not_utf8_fails_closed(self):
        self.assert_not_passed(*self.check(fixture(extra={"tole-rune-ui/src/bad.rs": b"\xff\xfe\n"})))

    def test_a_dangling_symlink_fails_closed(self):
        with tempfile.TemporaryDirectory() as d:
            root = os.path.join(d, "desktop")
            os.mkdir(root)
            tree(root, fixture())
            os.symlink(os.path.join(d, "nowhere"), os.path.join(root, "tole-rune-ui/src/link.rs"))
            env = dict(os.environ, CARGO=stub_cargo(d, metadata(shipped()).replace("@ROOT@", root)))
            done = subprocess.run(["bash", os.path.join(HERE, "arch-check.sh"), "desktop", root], capture_output=True, text=True, env=env)
        self.assert_not_passed(done.returncode, done.stdout + done.stderr)

    def test_usage_errors_are_exit_2(self):
        self.assertEqual(self.check(mode="bogus")[0], 2)
        done = subprocess.run(["bash", os.path.join(HERE, "arch-check.sh"), "desktop", "x", "--init"], capture_output=True, text=True)
        self.assertEqual(done.returncode, 2)

    def test_all_does_not_run_the_desktop_mode(self):
        with open(os.path.join(HERE, "arch-check.sh"), encoding="utf-8") as f:
            text = f.read()
        self.assertIn("all) lint kinds; lint size; lint unsafe; lint cora ;;", text)


# ---- the real cargo --------------------------------------------------------------------------------


MANIFEST = '[package]\nname = "{name}"\nversion = "0.0.0"\nedition = "2021"\n{kind}\n'


class RealCargo(unittest.TestCase):
    def run_guard(self, root):
        done = subprocess.run(["bash", os.path.join(HERE, "arch-check.sh"), "desktop", root], capture_output=True, text=True)
        return done.returncode, done.stdout + done.stderr

    def workspace(self, d, ui_kind='[package.metadata.tole]\nkind = "ui"', extra=None):
        files = {
            "Cargo.toml": '[workspace]\nresolver = "2"\nmembers = ["tole-rune-ui", "tole-rune-harness"]\n',
            "tole-rune-ui/Cargo.toml": MANIFEST.format(name="tole-rune-ui", kind=ui_kind),
            "tole-rune-ui/src/lib.rs": rs(5),
            "tole-rune-harness/Cargo.toml": MANIFEST.format(name="tole-rune-harness", kind='[package.metadata.tole]\nkind = "bin"'),
            "tole-rune-harness/src/main.rs": "fn main() {}\n",
        }
        files.update(extra or {})
        tree(d, files)

    def test_a_real_workspace_passes_then_fails_for_a_501_line_file_and_a_missing_kind(self):
        with tempfile.TemporaryDirectory() as d:
            self.workspace(d)
            rc, out = self.run_guard(d)
            self.assertEqual(rc, 0, out)
        with tempfile.TemporaryDirectory() as d:
            self.workspace(d, extra={"tole-rune-ui/src/big.rs": rs(501)})
            rc, out = self.run_guard(d)
            self.assertEqual(rc, 1, out)
            self.assertIn("501 lines", out)
        with tempfile.TemporaryDirectory() as d:
            self.workspace(d, ui_kind="")
            rc, out = self.run_guard(d)
            self.assertEqual(rc, 1, out)
            self.assertIn("tole-rune-ui: no kind", out)

    def test_a_target_set_by_path_outside_src_fails(self):
        with tempfile.TemporaryDirectory() as d:
            manifest = MANIFEST.format(name="tole-rune-ui", kind='[package.metadata.tole]\nkind = "ui"') + '[lib]\npath = "gen/lib.rs"\n'
            self.workspace(d, extra={"tole-rune-ui/Cargo.toml": manifest, "tole-rune-ui/gen/lib.rs": rs(3), "tole-rune-ui/src/other.rs": rs(1)})
            rc, out = self.run_guard(d)
            self.assertEqual(rc, 1, out)
            self.assertIn("is outside", out)

    def test_the_committed_desktop_workspace_passes(self):
        rc, out = self.run_guard(os.path.join(REPO, "desktop"))
        self.assertEqual(rc, 0, out)
        self.assertIn("tole-rune-harness bin", out)
        self.assertIn("tole-rune-ui ui", out)

    def test_the_default_root_of_the_mode_is_the_committed_desktop(self):
        done = subprocess.run(["bash", os.path.join(HERE, "arch-check.sh"), "desktop"], capture_output=True, text=True)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)


if __name__ == "__main__":
    unittest.main(verbosity=1)
