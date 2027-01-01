#!/usr/bin/env python3
"""Offline preparation policy tests. Fixtures are structural dummy bytes, not keys."""
import base64
import importlib.util
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("prepare_updater_release", Path(__file__).with_name("prepare-updater-release.py"))
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)

class PreparationTest(unittest.TestCase):
    def test_version(self):
        self.assertEqual(release.version_tuple("0.2.0"), (0, 2, 0))
        for bad in ("0.02.0", "1.2", "1.2.3-rc1", "1.2.3+build", "v1.2.3"):
            with self.assertRaises(ValueError):
                release.version_tuple(bad)
        release.strictly_newer("0.2.0", None)
        for v in ("0.1.0", "0.0.9"):
            with self.assertRaises(ValueError):
                release.strictly_newer(v, None)
        with self.assertRaises(ValueError):
            release.strictly_newer("0.2.0", "0.2.0")

    def test_public_key_format(self):
        dummy = b"untrusted comment: structural fixture\n" + base64.b64encode(b"Ed" + bytes(40)) + b"\n"
        fixture = base64.b64encode(dummy).decode()
        self.assertEqual(release.public_key(fixture)[1], dummy)
        for bad in ("", fixture + "\nOTHER=value", base64.b64encode(b"private").decode()):
            with self.assertRaises(ValueError):
                release.public_key(bad)

    def test_signed_metadata(self):
        filename = release.installer_name("0.2.0")
        def fixture(fields):
            return base64.b64encode(("untrusted comment: fixture\ninvalid\ntrusted comment: " + fields + "\ninvalid\n").encode()).decode()
        self.assertIn(b"version:0.2.0", release.signed_metadata(fixture("file:" + filename + "\tversion:0.2.0"), "0.2.0", filename))
        for fields in ("file:" + filename + "\tversion:0.1.0", "file:other.exe\tversion:0.2.0", "file:" + filename + "\tversion:0.2.0\tversion:0.2.0"):
            with self.assertRaises(ValueError):
                release.signed_metadata(fixture(fields), "0.2.0", filename)
        # Never treat structurally valid metadata as a verified signature.
        with patch.object(release.shutil, "which", return_value=None):
            with self.assertRaises(ValueError):
                release.verify_signature("missing", Path(filename), b"dummy", b"dummy")

    def test_keyless_ci(self):
        with tempfile.TemporaryDirectory() as directory:
            env = Path(directory) / "env"
            with patch.dict(os.environ, {"GITHUB_ENV": str(env), "GITHUB_REPOSITORY": release.PRIVATE_BUILD_REPOSITORY, "GITHUB_EVENT_NAME": "push", "GITHUB_REF": "refs/heads/review-fixture", "OWNER_UPDATE_PUBLIC_KEY": "must_not_be_used"}, clear=True), patch.object(release, "previous_public_version") as network:
                release.ci_prepare()
                network.assert_not_called()
            result = env.read_text()
            self.assertIn("AFTERGLOW_UPDATE_PUBLIC_KEY=\n", result)
            self.assertIn("AFTERGLOW_UPDATER_CANDIDATE=No\n", result)
            self.assertNotIn("must_not_be_used", result)

    def test_public_and_dispatch_are_keyless(self):
        version = release.app_version()
        for repository, event in [(release.REPOSITORY, "push"), (release.PRIVATE_BUILD_REPOSITORY, "workflow_dispatch")]:
            with tempfile.TemporaryDirectory() as directory:
                env = Path(directory) / "env"
                with patch.dict(os.environ, {"GITHUB_ENV": str(env), "GITHUB_REPOSITORY": repository, "GITHUB_EVENT_NAME": event, "GITHUB_REF": f"refs/tags/v{version}", "RELEASE_REPOSITORY_PRIVATE": "true"}, clear=True), patch.object(release, "previous_public_version") as network:
                    release.ci_prepare()
                    network.assert_not_called()
                self.assertIn("AFTERGLOW_UPDATE_PUBLIC_KEY=\n", env.read_text())

    def test_public_source_disables_even_fixture_private_tags(self):
        version = release.app_version()
        self.assertFalse(release.PRIVATE_TAG_CANDIDATES_ENABLED)
        with tempfile.TemporaryDirectory() as directory:
            env = Path(directory) / "env"
            with patch.dict(os.environ, {"GITHUB_ENV": str(env), "GITHUB_REPOSITORY": release.PRIVATE_BUILD_REPOSITORY, "GITHUB_EVENT_NAME": "push", "GITHUB_REF": f"refs/tags/v{version}", "RELEASE_REPOSITORY_PRIVATE": "true"}, clear=True), patch.object(release, "previous_public_version") as network, patch.object(release, "audit_locked") as audit:
                release.ci_prepare()
                network.assert_not_called()
                audit.assert_not_called()
            result = env.read_text()
            self.assertIn("AFTERGLOW_UPDATE_PUBLIC_KEY=\n", result)
            self.assertIn("AFTERGLOW_UPDATER_CANDIDATE=No\n", result)

    # Exercise the original eligibility policy under an explicitly mocked
    # fixture flag. The public source snapshot never enables this route.
    def test_private_tag_must_match_version_and_visibility(self):
        version = release.app_version()
        for ref, private in [("refs/tags/v0.0.1", "true"), (f"refs/tags/v{version}", "false")]:
            with patch.dict(os.environ, {"GITHUB_REPOSITORY": release.PRIVATE_BUILD_REPOSITORY, "GITHUB_EVENT_NAME": "push", "GITHUB_REF": ref, "RELEASE_REPOSITORY_PRIVATE": private}, clear=True), patch.object(release, "PRIVATE_TAG_CANDIDATES_ENABLED", True):
                with self.assertRaises(ValueError):
                    release.ci_prepare()

    def test_private_exact_tag_enables_only_reviewed_public_key(self):
        version = release.app_version()
        with tempfile.TemporaryDirectory() as directory:
            env = Path(directory) / "env"
            keyfile = Path(directory) / "fixture.pub"
            dummy = b"untrusted comment: structural fixture\n" + base64.b64encode(b"Ed" + bytes(40)) + b"\n"
            fixture = base64.b64encode(dummy).decode()
            keyfile.write_text(fixture)
            fingerprint = release.public_key(fixture)[2]
            with patch.dict(os.environ, {"GITHUB_ENV": str(env), "GITHUB_REPOSITORY": release.PRIVATE_BUILD_REPOSITORY, "GITHUB_EVENT_NAME": "push", "GITHUB_REF": f"refs/tags/v{version}", "RELEASE_REPOSITORY_PRIVATE": "true"}, clear=True), patch.object(release, "PRIVATE_TAG_CANDIDATES_ENABLED", True), patch.object(release, "PUBLIC_KEY_FILE", keyfile), patch.object(release, "previous_public_version", return_value=None) as network, patch.object(release, "audit_locked") as audit:
                with self.assertRaises(ValueError):
                    release.ci_prepare()
                network.assert_not_called()
                audit.assert_not_called()
                with patch.object(release, "PUBLIC_KEY_SHA256", fingerprint):
                    release.ci_prepare()
                network.assert_called_once()
                audit.assert_called_once()
            self.assertIn("AFTERGLOW_UPDATER_CANDIDATE=Yes\n", env.read_text())
            self.assertIn("AFTERGLOW_UPDATE_PUBLIC_KEY=" + fixture + "\n", env.read_text())
            self.assertIn("AFTERGLOW_UPDATE_KEY_FINGERPRINT=" + fingerprint, env.read_text())

    def test_manifest(self):
        manifest = release.make_manifest("0.2.0", "synthetic")
        self.assertEqual(manifest["platforms"]["windows-x86_64-nsis"]["url"], "https://github.com/suprajithkatta/afterglow-studio/releases/download/v0.2.0/Afterglow_0.2.0_x64-setup.exe")

    def test_checksum_tampering(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)
            artifact = path / "installer.exe"
            artifact.write_bytes(b"synthetic")
            (path / "SHA256SUMS.txt").write_text(release.sha256(artifact) + "  installer.exe\n")
            release.verify_checksums(path, ["installer.exe"])
            artifact.write_bytes(b"changed")
            with self.assertRaises(ValueError):
                release.verify_checksums(path, ["installer.exe"])

if __name__ == "__main__":
    unittest.main()
